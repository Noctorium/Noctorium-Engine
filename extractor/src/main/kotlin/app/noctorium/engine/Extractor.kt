package app.noctorium.engine

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.schabi.newpipe.extractor.NewPipe
import org.schabi.newpipe.extractor.ServiceList
import org.schabi.newpipe.extractor.downloader.Downloader
import org.schabi.newpipe.extractor.downloader.Request
import org.schabi.newpipe.extractor.downloader.Response
import org.schabi.newpipe.extractor.search.SearchInfo
import org.schabi.newpipe.extractor.services.youtube.linkHandler.YoutubeSearchQueryHandlerFactory
import org.schabi.newpipe.extractor.stream.AudioStream
import org.schabi.newpipe.extractor.stream.AudioTrackType
import org.schabi.newpipe.extractor.stream.DeliveryMethod
import org.schabi.newpipe.extractor.stream.StreamInfoItem

interface Backend {
    fun resolve(url: String): JsonElement
    fun search(provider: String, query: String): JsonElement
    fun suggest(query: String): JsonElement
}

class Extractor(http: Downloader) : Backend {
    private val asking = ThreadLocal<Boolean>()

    init {
        // NewPipe has one way out for the whole program. An app with NewPipe of its own keeps the one it set.
        val before: Downloader? = NewPipe.getDownloader()
        NewPipe.init(
            object : Downloader() {
                override fun execute(request: Request): Response = (if (asking.get() == true) http else before ?: http).execute(request)
            },
            NewPipe.getPreferredLocalization(),
            NewPipe.getPreferredContentCountry(),
        )
    }

    private fun <T> ask(question: () -> T): T {
        asking.set(true)
        return try { question() } finally { asking.remove() }
    }

    /** Only the audio: NewPipe's own getInfo also solves every video stream, which is most of the time it takes. */
    override fun resolve(url: String): JsonElement = ask {
        val page = NewPipe.getServiceByUrl(url).getStreamExtractor(url)
        page.fetchPage()
        val stream = best(page.audioStreams)
        // A live stream has no audio of its own, only the broadcast.
        val live = if (stream == null) page.hlsUrl.takeIf(String::isNotBlank) ?: error("No audio in $url") else null
        buildJsonObject {
            if (stream == null) {
                put("url", live)
                put("hls", true)
                return@buildJsonObject
            }
            put("url", stream.content)
            put("hls", stream.deliveryMethod == DeliveryMethod.HLS)
            put("mime", stream.format?.mimeType)
        }
    }

    private fun best(streams: List<AudioStream>): AudioStream? = streams
        .filter { it.isUrl && (it.deliveryMethod == DeliveryMethod.PROGRESSIVE_HTTP || it.deliveryMethod == DeliveryMethod.HLS) }
        // Plain HTTP starts sooner than HLS, so it wins at any bitrate; a dubbed track never beats the original.
        .maxWithOrNull(
            compareBy<AudioStream> { it.deliveryMethod == DeliveryMethod.PROGRESSIVE_HTTP }
                .thenBy { it.audioTrackType == null || it.audioTrackType == AudioTrackType.ORIGINAL }
                .thenBy { it.averageBitrate },
        )

    override fun search(provider: String, query: String): JsonElement = ask {
        val (service, filter) = when (provider) {
            "youtube_music" -> ServiceList.YouTube to YoutubeSearchQueryHandlerFactory.MUSIC_SONGS
            "youtube" -> ServiceList.YouTube to YoutubeSearchQueryHandlerFactory.VIDEOS
            "soundcloud" -> ServiceList.SoundCloud to "tracks"
            else -> error("Unknown provider $provider")
        }
        val found = SearchInfo.getInfo(service, service.searchQHFactory.fromQuery(query, listOf(filter), ""))
        buildJsonArray {
            found.relatedItems.filterIsInstance<StreamInfoItem>().forEach { add(track(it, provider)) }
        }
    }

    override fun suggest(query: String): JsonElement =
        ask { JsonArray(ServiceList.YouTube.suggestionExtractor.suggestionList(query).map(::JsonPrimitive)) }

    private fun track(item: StreamInfoItem, provider: String): JsonObject = buildJsonObject {
        put("provider", provider)
        put("url", item.url)
        put("title", item.name)
        put("artist", item.uploaderName.orEmpty())
        put("durationMs", item.duration.takeIf { it > 0 }?.times(1000))
        put("artwork", item.thumbnails.maxByOrNull { it.height }?.url)
        put("plays", item.viewCount.takeIf { it > 0 })
    }
}
