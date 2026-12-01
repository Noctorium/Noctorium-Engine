package app.noctorium.engine

import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.put
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicLong
import kotlin.concurrent.thread
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

@Serializable
enum class Provider {
    @SerialName("youtube_music") YOUTUBE_MUSIC,
    @SerialName("youtube") YOUTUBE,
    @SerialName("soundcloud") SOUNDCLOUD,
}

@Serializable
data class Track(
    val provider: Provider,
    val url: String,
    val title: String,
    val artist: String = "",
    val durationMs: Long? = null,
    val artwork: String? = null,
    val plays: Long? = null,
    /** The same song elsewhere, which is played when [url] will not be. */
    val also: List<String> = emptyList(),
)

/**
 * Where a song's audio is, until [expires] (seconds since 1970). The player asks with [headers], from the song's start:
 * the whole song then comes at once, and plays on when the network goes.
 */
@Serializable
data class Stream(
    val url: String,
    val hls: Boolean = false,
    val mime: String? = null,
    val headers: Map<String, String> = emptyMap(),
    val expires: Long = 0,
)

class EngineException(message: String) : Exception(message)

/** The engine in an app. One for the whole app: what it remembers, and its warm connections, are why it is quick. */
class NoctoriumEngine : AutoCloseable {
    private class Asked(val answer: CancellableContinuation<JsonElement>, val partly: (JsonElement) -> Unit)

    private val json = Json { ignoreUnknownKeys = true }
    private val asked = ConcurrentHashMap<Long, Asked>()
    private val ids = AtomicLong()
    private val extractor = Extractor(Http())
    private val workers = Executors.newFixedThreadPool(6) { Thread(it, "noctorium-newpipe").apply { isDaemon = true } }

    // Nothing may reach the Rust core once it is freed: every call to it is made under this.
    private val lock = Any()
    private var closed = false
    private val handle = Native.create().also { check(it != 0L) { "The engine could not start" } }

    init {
        thread(name = "noctorium-engine", isDaemon = true) {
            while (true) take(Native.next(handle) ?: break)
            synchronized(lock) { Native.free(handle) }
            // Last: until the core has said its last line it may still have questions for them.
            workers.shutdown()
        }
    }

    /** A line out of the core: a question for NewPipe, or an answer. */
    private fun take(line: String) {
        val text = line.substring(1)
        if (line[0] == 'N') {
            workers.execute {
                handle(text, extractor)?.let { reply -> synchronized(lock) { if (!closed) Native.newpipe(handle, reply.toString()) } }
            }
            return
        }
        val reply = json.parseToJsonElement(text).jsonObject
        val id = reply.getValue("id").jsonPrimitive.long
        // A search's list so far: its answer is still to come.
        reply["partly"]?.let { so -> asked[id]?.let { runCatching { it.partly(so) } }; return }
        val waiting = asked.remove(id)?.answer ?: return
        reply["error"]?.let { return waiting.resumeWithException(EngineException(it.jsonPrimitive.content)) }
        waiting.resume(reply.getValue("ok"))
    }

    private suspend fun ask(op: String, partly: (JsonElement) -> Unit = {}, more: JsonObjectBuilder.() -> Unit): JsonElement =
        suspendCancellableCoroutine { answer ->
            val id = ids.incrementAndGet()
            val request: JsonObject = buildJsonObject {
                put("id", id)
                put("op", op)
                more()
            }
            synchronized(lock) {
                if (closed) {
                    answer.resumeWithException(EngineException("The engine is closed"))
                    return@suspendCancellableCoroutine
                }
                asked[id] = Asked(answer, partly)
                answer.invokeOnCancellation { asked.remove(id) }
                Native.send(handle, request.toString())
            }
        }

    /** [soFar] is given the list each time a service answers, on a thread of the engine's: the first in a fraction of a second. */
    suspend fun search(query: String, providers: List<Provider> = Provider.entries, soFar: (List<Track>) -> Unit = {}): List<Track> =
        json.decodeFromJsonElement(
            ask("search", { soFar(json.decodeFromJsonElement(it)) }) {
                put("query", query)
                put("providers", json.encodeToJsonElement(providers))
            },
        )

    suspend fun suggest(query: String): List<String> = json.decodeFromJsonElement(ask("suggest") { put("query", query) })

    /** Where [track]'s audio is. Asked early for the next song in a queue, and the answer ignored, it is then ready. */
    suspend fun resolve(track: Track): Stream = json.decodeFromJsonElement(ask("resolve") { put("track", json.encodeToJsonElement(track)) })

    suspend fun resolve(url: String): Stream = json.decodeFromJsonElement(ask("resolve") { put("url", url) })

    /** The player was refused [url]'s audio. Null, for all of them, when the phone has changed networks. */
    suspend fun forget(url: String?) {
        ask("forget") { url?.let { put("url", it) } }
    }

    override fun close() {
        synchronized(lock) {
            if (closed) return
            closed = true
            Native.close(handle)
        }
        asked.keys.forEach { id -> asked.remove(id)?.answer?.resumeWithException(EngineException("The engine is closed")) }
    }
}
