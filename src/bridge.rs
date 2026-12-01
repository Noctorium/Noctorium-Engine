//! The engine inside a Kotlin app, on Android or a computer. Lines go in with `send` (requests) and `newpipe` (the extractor's answers), and
//! come out of `next`, which waits: `A` then an answer, or `N` then a question for the extractor. One thread of the
//! app's calls `next` in a loop, so Rust never has to call into Java.

use crate::newpipe::NewPipe;
use crate::{Engine, Options, serve};
use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::{jlong, jstring};
use std::sync::{Arc, Mutex};
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

struct Bridge {
    runtime: Runtime,
    engine: Arc<Engine>,
    out: UnboundedSender<String>,
    outgoing: Mutex<UnboundedReceiver<String>>,
}

/// Every call but `free` is made by Kotlin only while the engine is open, so the address is one `create` gave.
fn bridge(handle: jlong) -> &'static Bridge {
    unsafe { &*(handle as *const Bridge) }
}

fn text(env: &mut JNIEnv, line: &JString) -> Option<String> {
    env.get_string(line).ok().map(Into::into)
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_noctorium_engine_Native_create(_: JNIEnv, _: JClass) -> jlong {
    // Two threads: it waits on the network, and a phone has better uses for its cores.
    let Ok(runtime) = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() else { return 0 };
    let (out, outgoing) = unbounded_channel::<String>();
    let (ask, mut asked) = unbounded_channel::<String>();
    let questions = out.clone();
    runtime.spawn(async move {
        while let Some(line) = asked.recv().await {
            let _ = questions.send(format!("N{line}"));
        }
    });
    let engine = Engine::new(Options { newpipe: NewPipe::host(ask), yt_dlp: None });
    let warm = engine.clone();
    runtime.spawn(async move { warm.warm().await });
    Box::into_raw(Box::new(Bridge { runtime, engine, out, outgoing: Mutex::new(outgoing) })) as jlong
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_noctorium_engine_Native_send(mut env: JNIEnv, _: JClass, handle: jlong, line: JString) {
    let Some(line) = text(&mut env, &line) else { return };
    let bridge = bridge(handle);
    let (engine, out) = (bridge.engine.clone(), bridge.out.clone());
    bridge.runtime.spawn(async move {
        serve::request(&engine, &line, &|answer| {
            let _ = out.send(format!("A{answer}"));
        })
        .await;
    });
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_noctorium_engine_Native_newpipe(mut env: JNIEnv, _: JClass, handle: jlong, line: JString) {
    if let Some(line) = text(&mut env, &line) {
        bridge(handle).engine.newpipe_answered(&line);
    }
}

/// The next line, or null once the engine is closed.
#[unsafe(no_mangle)]
extern "system" fn Java_app_noctorium_engine_Native_next(env: JNIEnv, _: JClass, handle: jlong) -> jstring {
    let line = bridge(handle).outgoing.lock().ok().and_then(|mut o| o.blocking_recv());
    match line.filter(|l| !l.is_empty()) {
        Some(line) => env.new_string(line).map_or(std::ptr::null_mut(), |s| s.into_raw()),
        None => std::ptr::null_mut(),
    }
}

/// Ends `next`.
#[unsafe(no_mangle)]
extern "system" fn Java_app_noctorium_engine_Native_close(_: JNIEnv, _: JClass, handle: jlong) {
    let _ = bridge(handle).out.send(String::new());
}

/// After the last call of every other kind.
#[unsafe(no_mangle)]
extern "system" fn Java_app_noctorium_engine_Native_free(_: JNIEnv, _: JClass, handle: jlong) {
    let bridge = unsafe { Box::from_raw(handle as *mut Bridge) };
    bridge.runtime.shutdown_background();
}
