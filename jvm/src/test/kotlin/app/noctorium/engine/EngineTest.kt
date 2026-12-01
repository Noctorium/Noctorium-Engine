package app.noctorium.engine

import kotlinx.coroutines.runBlocking
import org.schabi.newpipe.extractor.NewPipe
import org.schabi.newpipe.extractor.downloader.Downloader
import org.schabi.newpipe.extractor.downloader.Request
import org.schabi.newpipe.extractor.downloader.Response
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

class EngineTest {
    @Test
    fun `the core is in the jar for this computer, and starts and stops`() = runBlocking {
        val engine = NoctoriumEngine()
        assertEquals(emptyList(), engine.search("  "))
        assertFailsWith<EngineException> { engine.resolve("https://example.com/song") }
        engine.close()
        engine.close()
        assertFailsWith<EngineException> { engine.suggest("x") }
        repeat(10) { NoctoriumEngine().close() }
    }

    @Test
    fun `an app's own NewPipe keeps its own way out`() {
        val asked = mutableListOf<String>()
        fun way(name: String) = object : Downloader() {
            override fun execute(request: Request): Response {
                asked += name
                return Response(500, "no", emptyMap(), "", request.url())
            }
        }
        NewPipe.init(way("app"))
        val extractor = Extractor(way("engine"))
        runCatching { NewPipe.getDownloader().get("https://example.com") }
        assertEquals(listOf("app"), asked)
        asked.clear()
        runCatching { extractor.suggest("x") }
        assertTrue(asked.isNotEmpty() && asked.all { it == "engine" }, "$asked")
        asked.clear()
        runCatching { NewPipe.getDownloader().get("https://example.com") }
        assertEquals(listOf("app"), asked)
    }

    @Test
    fun `finds and resolves real songs`() = runBlocking {
        if (System.getProperty("live") == null) return@runBlocking
        NoctoriumEngine().use { engine ->
            for (query in listOf("daft punk around the world", "nujabes feather")) {
                val found = engine.search(query, listOf(Provider.YOUTUBE_MUSIC))
                val stream = engine.resolve(found.first())
                println("$query -> ${found.first().title} by ${found.first().artist}, ${stream.headers}")
                assertTrue(stream.url.startsWith("https://"))
            }
        }
    }
}
