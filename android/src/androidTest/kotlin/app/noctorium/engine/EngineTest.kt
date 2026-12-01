package app.noctorium.engine

import android.media.MediaPlayer
import android.net.Uri
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Test
import org.junit.runner.RunWith
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue
import kotlin.time.measureTimedValue

/** On a phone or an emulator, against the real services: `./gradlew connectedDebugAndroidTest`, then `adb logcat -s EngineTest`. */
@RunWith(AndroidJUnit4::class)
class EngineTest {
    private fun say(text: String) = Log.i("EngineTest", text)

    @Test
    fun searches_finds_audio_and_plays_it() = runBlocking {
        NoctoriumEngine().use { engine ->
            // The first is while it warms up, as it is for somebody who has just opened the app.
            for (query in listOf("daft punk around the world", "dont stpo me now", "nujabes feather", "billie eilish birds of a feather")) {
                val started = System.nanoTime()
                var first = 0L
                val (found, whole) = measureTimedValue { engine.search(query) { if (first == 0L) first = (System.nanoTime() - started) / 1_000_000 } }
                delay(50)
                val (stream, audio) = measureTimedValue { engine.resolve(found.first()) }
                val (_, again) = measureTimedValue { engine.resolve(found.first()) }
                say("$query: first $first ms, all ${whole.inWholeMilliseconds} ms, audio ${audio.inWholeMilliseconds} ms, again ${again.inWholeMicroseconds} us -> ${found.first().title} by ${found.first().artist}")
                assertTrue(found.size > 10)
                assertTrue(stream.url.startsWith("https://"))
            }
            val stream = engine.resolve(engine.search("daft punk around the world").first())
            val playing = CountDownLatch(1)
            var problem = ""
            val player = MediaPlayer()
            player.setOnPreparedListener { it.start() }
            player.setOnErrorListener { _, what, extra -> problem = "$what/$extra"; playing.countDown(); true }
            player.setOnInfoListener { _, what, _ -> say("player $what"); false }
            var loaded = 0
            player.setOnBufferingUpdateListener { _, percent -> loaded = percent }
            player.setDataSource(InstrumentationRegistry.getInstrumentation().targetContext, Uri.parse(stream.url), stream.headers)
            player.prepareAsync()
            for (i in 1..40) if (problem.isEmpty() && !runCatching { player.currentPosition > 2_000 }.getOrDefault(false)) playing.await(500, TimeUnit.MILLISECONDS)
            say("played to ${player.currentPosition} of ${player.duration} ms $problem")
            assertEquals("", problem)
            assertTrue(player.currentPosition > 2_000)
            assertTrue(player.duration > 400_000, "the whole song, not a part of it")
            for (i in 1..40) if (loaded < 100) delay(500)
            say("loaded $loaded% at ${player.currentPosition} ms")
            assertEquals(100, loaded, "all of it loaded early, for when the network goes")
            player.release()
        }
    }

    @Test
    fun thirty_songs_resolve() = runBlocking {
        NoctoriumEngine().use { engine ->
            val failed = mutableListOf<String>()
            val times = mutableListOf<Long>()
            for (query in listOf("taylor swift", "kendrick lamar", "bad bunny", "skrillex", "bach")) {
                for (track in engine.search(query).take(6)) {
                    val (stream, took) = measureTimedValue { runCatching { engine.resolve(track) } }
                    times += took.inWholeMilliseconds
                    stream.onFailure { failed += "${track.title} ${track.url}: ${it.message}" }
                }
            }
            say("${times.size - failed.size} of ${times.size}, median ${times.sorted()[times.size / 2]} ms; $failed")
            assertTrue(failed.size <= 2, "$failed")
        }
    }

    @Test
    fun failures_are_told_and_closing_is_safe() = runBlocking {
        val engine = NoctoriumEngine()
        assertTrue(engine.suggest("daft pu").any { "daft punk" in it })
        assertFailsWith<EngineException> { engine.resolve("https://example.com/song") }
        assertFailsWith<EngineException> { engine.resolve("https://youtu.be/AAAAAAAAAAA") }
        assertEquals(emptyList(), engine.search("  "))
        // Cancelled while it is being found, as when somebody types on; and many at once.
        launch { engine.search("queen") }.also { delay(30) }.cancel()
        val same = List(20) { async { engine.resolve("https://youtu.be/4NRXx6U8ABQ").url } }.awaitAll()
        assertEquals(1, same.toSet().size)
        engine.forget(null)
        // Closed in the middle of things: told so, and not brought down.
        val cut = async { runCatching { engine.search("abba") } }
        delay(60)
        engine.close()
        engine.close()
        assertTrue(cut.await().isFailure)
        assertFailsWith<EngineException> { engine.suggest("x") }
        // Opened and closed over and over.
        repeat(20) { NoctoriumEngine().close() }
        delay(2_000)
    }
}
