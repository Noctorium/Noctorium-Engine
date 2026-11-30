package app.noctorium.engine

import kotlinx.serialization.json.JsonObject
import java.io.BufferedWriter
import java.io.OutputStreamWriter
import java.util.concurrent.Executors

/**
 * The engine's NewPipe worker: one request per line in, one answer per line out, in whatever order they finish.
 *
 *   {"id":1,"op":"resolve","url":"https://..."}  ->  {"id":1,"ok":{"url":"https://...","mime":"audio/webm"}}
 *   anything that fails                          ->  {"id":1,"error":"why"}
 *
 * It stays running, so the JVM starting and YouTube's player code being fetched are paid for once.
 */
fun main() {
    val out = BufferedWriter(OutputStreamWriter(System.out, Charsets.UTF_8))
    // Nothing but answers may reach stdout: a library that prints would corrupt the protocol.
    System.setOut(System.err)
    val extractor = Extractor(Http())
    // Daemon threads: when the engine closes our input we leave, whatever is still being asked.
    val workers = Executors.newFixedThreadPool(6) { Thread(it).apply { isDaemon = true } }
    fun answer(line: JsonObject) = synchronized(out) {
        out.write(line.toString())
        out.write("\n")
        out.flush()
    }
    System.`in`.bufferedReader(Charsets.UTF_8).lineSequence()
        .filter(String::isNotBlank)
        .forEach { line -> workers.execute { handle(line, extractor)?.let(::answer) } }
}
