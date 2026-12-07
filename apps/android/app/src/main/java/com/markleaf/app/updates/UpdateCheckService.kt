package com.markleaf.app.updates

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.SocketTimeoutException
import java.net.URL
import java.security.MessageDigest

/** 检查更新的网络部分（HttpURLConnection，无额外依赖）。超时与请求头对齐桌面
 *  UpdateCheckService：请求 15 秒、整体 20 秒。 */
internal class UpdateCheckService(
    private val apiUrl: String = UpdatePolicy.API_URL,
    private val connectTimeoutMillis: Int = 15_000,
    private val readTimeoutMillis: Int = 15_000,
) {
    sealed class FetchError : Exception() {
        class Offline : FetchError()
        class TimedOut : FetchError()
        class ConnectionFailed(cause: Throwable) : FetchError() {
            init { initCause(cause) }
        }
        class HttpStatus(val code: Int) : FetchError()
        class InvalidResponse(cause: Throwable? = null) : FetchError() {
            init { cause?.let { initCause(it) } }
        }
    }

    sealed class Result {
        data class Success(val release: Release) : Result()
        data class Failure(val error: FetchError) : Result()
    }

    private val json = Json { ignoreUnknownKeys = true }

    suspend fun fetchLatestRelease(): Result = withContext(Dispatchers.IO) {
        var connection: HttpURLConnection? = null
        try {
            connection = (URL(apiUrl).openConnection() as HttpURLConnection).apply {
                requestMethod = "GET"
                connectTimeout = connectTimeoutMillis
                readTimeout = readTimeoutMillis
                instanceFollowRedirects = true
                setRequestProperty("Accept", "application/vnd.github+json")
                setRequestProperty("Content-Type", "application/json")
                setRequestProperty("Cache-Control", "no-cache")
                // GitHub API 要求 User-Agent，缺省会返回 403
                setRequestProperty("User-Agent", "MarkLeaf-Android")
            }
            val code = connection.responseCode
            if (code != HttpURLConnection.HTTP_OK) {
                return@withContext Result.Failure(FetchError.HttpStatus(code))
            }
            val text = connection.inputStream.bufferedReader().use { it.readText() }
            Result.Success(UpdatePolicy.parse(json, text))
        } catch (exception: SocketTimeoutException) {
            Result.Failure(FetchError.TimedOut())
        } catch (exception: IOException) {
            Result.Failure(FetchError.ConnectionFailed(exception))
        } catch (exception: Exception) {
            Result.Failure(FetchError.InvalidResponse(exception))
        } finally {
            connection?.disconnect()
        }
    }

    /** 下载文件到 [target]；进度回调 (已读字节, 总字节或 -1)。完成后返回文件。 */
    suspend fun download(url: String, target: File, onProgress: (Long, Long) -> Unit = { _, _ -> }): File =
        withContext(Dispatchers.IO) {
            var connection: HttpURLConnection? = null
            try {
                connection = (URL(url).openConnection() as HttpURLConnection).apply {
                    requestMethod = "GET"
                    connectTimeout = connectTimeoutMillis
                    readTimeout = readTimeoutMillis
                    instanceFollowRedirects = true
                    setRequestProperty("User-Agent", "MarkLeaf-Android")
                    setRequestProperty("Accept", "application/octet-stream, */*")
                }
                val code = connection.responseCode
                if (code != HttpURLConnection.HTTP_OK) {
                    throw FetchError.HttpStatus(code)
                }
                val total = connection.contentLengthLong
                target.parentFile?.mkdirs()
                connection.inputStream.use { input ->
                    target.outputStream().use { output ->
                        val buffer = ByteArray(64 * 1024)
                        var read = 0L
                        while (true) {
                            val count = input.read(buffer)
                            if (count < 0) break
                            output.write(buffer, 0, count)
                            read += count
                            onProgress(read, total)
                        }
                    }
                }
                target
            } finally {
                connection?.disconnect()
            }
        }

    /** 下载小文本文件（SHA256SUMS.txt）。 */
    suspend fun downloadText(url: String): String = withContext(Dispatchers.IO) {
        var connection: HttpURLConnection? = null
        try {
            connection = (URL(url).openConnection() as HttpURLConnection).apply {
                requestMethod = "GET"
                connectTimeout = connectTimeoutMillis
                readTimeout = readTimeoutMillis
                instanceFollowRedirects = true
                setRequestProperty("User-Agent", "MarkLeaf-Android")
            }
            val code = connection.responseCode
            if (code != HttpURLConnection.HTTP_OK) throw FetchError.HttpStatus(code)
            connection.inputStream.bufferedReader().use { it.readText() }
        } finally {
            connection?.disconnect()
        }
    }

    companion object {
        /** 文件的 SHA-256（小写十六进制）。 */
        fun sha256(file: File): String {
            val digest = MessageDigest.getInstance("SHA-256")
            file.inputStream().use { input ->
                val buffer = ByteArray(64 * 1024)
                while (true) {
                    val count = input.read(buffer)
                    if (count < 0) break
                    digest.update(buffer, 0, count)
                }
            }
            return digest.digest().joinToString("") { "%02x".format(it) }
        }

        fun bytesSha256(bytes: ByteArray): String =
            MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
    }
}
