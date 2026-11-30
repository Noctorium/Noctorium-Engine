package app.noctorium.engine

import okhttp3.OkHttpClient
import okhttp3.Request as OkRequest
import okhttp3.RequestBody.Companion.toRequestBody
import org.schabi.newpipe.extractor.downloader.Downloader
import org.schabi.newpipe.extractor.downloader.Request
import org.schabi.newpipe.extractor.downloader.Response
import org.schabi.newpipe.extractor.exceptions.ReCaptchaException
import java.util.concurrent.TimeUnit

/** NewPipe's way out to the network: one client, so every request after the first reuses a warm connection. */
class Http : Downloader() {
    private val client = OkHttpClient.Builder()
        .connectTimeout(8, TimeUnit.SECONDS)
        .readTimeout(15, TimeUnit.SECONDS)
        .build()

    override fun execute(request: Request): Response {
        if (unneeded(request.url())) return Response(200, "OK", emptyMap(), NOTHING, request.url())
        val body = request.dataToSend()?.toRequestBody(null)
        val ask = OkRequest.Builder().url(request.url()).method(request.httpMethod(), body)
        // Added one by one: a name may carry several values.
        request.headers().forEach { (name, values) -> values.forEach { ask.addHeader(name, it) } }
        if (request.headers().keys.none { it.equals("User-Agent", ignoreCase = true) }) ask.header("User-Agent", AGENT)
        client.newCall(ask.build()).execute().use { reply ->
            if (reply.code == 429) throw ReCaptchaException("The service asked for a captcha", request.url())
            return Response(reply.code, reply.message, reply.headers.toMultimap(), reply.body?.string(), reply.request.url.toString())
        }
    }

    internal companion object {
        private const val AGENT = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0"

        /** NewPipe takes an answer shorter than fifty characters for a failure. */
        private const val NOTHING = """{"contents":{},"note":"not asked: the engine only wants the audio"}"""

        /**
         * What a video's page holds besides its audio: half a megabyte of related videos, and its description. NewPipe
         * asks for both after it has the audio, and they were four fifths of the wait for a song.
         */
        fun unneeded(url: String) = "/youtubei/v1/next?" in url || ("/youtubei/v1/player?" in url && "fields=microformat" in url)
    }
}
