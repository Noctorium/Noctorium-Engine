package app.noctorium.engine

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class ProtocolTest {
    private val backend = object : Backend {
        override fun resolve(url: String): JsonElement = if (url == "gone") error("It is gone") else JsonPrimitive("audio of $url")
        override fun search(provider: String, query: String): JsonElement = JsonPrimitive("$provider: $query")
        override fun suggest(query: String): JsonElement = JsonPrimitive(query)
    }

    private fun said(line: String) = handle(line, backend)?.toString()

    @Test
    fun `an answer carries its question's id`() {
        assertEquals("""{"id":7,"ok":"audio of u"}""", said("""{"id":7,"op":"resolve","url":"u"}"""))
        assertEquals("""{"id":8,"ok":"youtube: a"}""", said("""{"id":8,"op":"search","provider":"youtube","query":"a"}"""))
    }

    @Test
    fun `a failure is an answer`() {
        assertEquals("""{"id":1,"error":"It is gone"}""", said("""{"id":1,"op":"resolve","url":"gone"}"""))
        assertEquals("""{"id":2,"error":"url is missing"}""", said("""{"id":2,"op":"resolve"}"""))
        assertEquals("""{"id":3,"error":"Unknown op x"}""", said("""{"id":3,"op":"x"}"""))
    }

    @Test
    fun `what cannot be answered is not`() {
        assertNull(said("not json"))
        assertNull(said("""{"op":"resolve"}"""))
    }

    @Test
    fun `only what is not audio is left unasked`() {
        assertTrue(Http.unneeded("https://www.youtube.com/youtubei/v1/next?prettyPrint=false"))
        assertTrue(Http.unneeded("https://www.youtube.com/youtubei/v1/player?prettyPrint=false&${'$'}fields=microformat,videoDetails"))
        assertFalse(Http.unneeded("https://youtubei.googleapis.com/youtubei/v1/player?prettyPrint=false&t=a&id=b"))
        assertFalse(Http.unneeded("https://music.youtube.com/youtubei/v1/search?prettyPrint=false"))
    }
}
