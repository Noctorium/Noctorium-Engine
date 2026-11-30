package app.noctorium.engine

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.put

/** The answer to one line, or null when it carries no id to answer to. */
internal fun handle(line: String, extractor: Backend): JsonObject? {
    val request = runCatching { Json.parseToJsonElement(line).jsonObject }.getOrNull() ?: return null
    val id = runCatching { request.getValue("id").jsonPrimitive.long }.getOrNull() ?: return null
    fun text(name: String) = request[name]?.jsonPrimitive?.content ?: error("$name is missing")
    val reply: Result<JsonElement> = runCatching {
        when (val op = text("op")) {
            "resolve" -> extractor.resolve(text("url"))
            "search" -> extractor.search(text("provider"), text("query"))
            "suggest" -> extractor.suggest(text("query"))
            else -> error("Unknown op $op")
        }
    }
    return buildJsonObject {
        put("id", id)
        reply.fold({ put("ok", it) }, { put("error", it.message ?: it.javaClass.simpleName) })
    }
}
