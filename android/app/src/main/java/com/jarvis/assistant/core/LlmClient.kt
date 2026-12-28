package com.jarvis.assistant.core

import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

/** Minimal OpenAI-compatible chat client with function calling (HTTP only, no SDK). */
class LlmClient {
    fun chat(settings: SettingsStore, messages: JSONArray, tools: JSONArray): JSONObject {
        val base = settings.llmBaseUrl.trim().trimEnd('/')
        val endpoint = if (base.endsWith("/chat/completions")) base else "$base/chat/completions"
        val body = JSONObject().apply {
            put("model", settings.llmModel)
            put("messages", messages)
            if (tools.length() > 0) {
                put("tools", tools)
                put("tool_choice", "auto")
            }
            put("temperature", 0.35)
            put("stream", false)
        }
        val conn = (URL(endpoint).openConnection() as HttpURLConnection).apply {
            requestMethod = "POST"
            connectTimeout = 20000
            readTimeout = 90000
            doOutput = true
            setRequestProperty("Content-Type", "application/json")
            if (settings.llmApiKey.isNotBlank()) {
                setRequestProperty("Authorization", "Bearer ${settings.llmApiKey}")
            }
            if (endpoint.contains("openrouter.ai", ignoreCase = true)) {
                setRequestProperty("HTTP-Referer", "http://localhost")
                setRequestProperty("X-Title", "JARVIS Android Assistant")
            }
        }
        try {
            conn.outputStream.use { it.write(body.toString().toByteArray(Charsets.UTF_8)) }
            val code = conn.responseCode
            val stream = if (code in 200..299) conn.inputStream else conn.errorStream
            val raw = try {
                stream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() } ?: ""
            } catch (_: Exception) {
                ""
            }
            if (code !in 200..299) {
                val detail = extractError(raw)
                throw IOException(
                    when (code) {
                        401, 403 -> "The model rejected the API key."
                        404 -> "The model endpoint or model name was not found."
                        else -> "The model returned an error ($code).${if (detail.isBlank()) "" else " $detail"}"
                    }
                )
            }
            val data = try {
                JSONObject(raw)
            } catch (_: Exception) {
                throw IOException("The model returned an unreadable response.")
            }
            val choices = data.optJSONArray("choices")
            val message = choices?.optJSONObject(0)?.optJSONObject("message")
                ?: throw IOException("The model returned no message.")
            if (!message.has("role")) message.put("role", "assistant")
            if (message.isNull("content")) message.put("content", "")
            return message
        } catch (e: IOException) {
            throw e
        } catch (e: Exception) {
            throw IOException("Could not reach the model endpoint. Check the base URL and the connection.")
        } finally {
            conn.disconnect()
        }
    }

    private fun extractError(raw: String): String {
        return try {
            val obj = JSONObject(raw)
            val err = obj.opt("error")
            val text = when (err) {
                is JSONObject -> err.optString("message", "")
                is String -> err
                else -> ""
            }
            text.ifBlank { raw }.replace(Regex("\\s+"), " ").take(160)
        } catch (_: Exception) {
            raw.replace(Regex("\\s+"), " ").take(160)
        }
    }
}
