package com.markleaf.app.fonts

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.security.MessageDigest

/** 三端共用的测试样本（tests/fixtures/optional-fonts）：归档读取器、归档条目校验、
 *  PostScript 名称读取各跑一遍。macOS 和 Windows 的测试读的是同一批文件、同一份期望，
 *  哪一端和大家不一样，两边的测试会各报一次。一个用例跑完所有样本再汇总，
 *  这样一次就能看全两端的差异，而不是修一个才看见下一个。 */
class OptionalFontVectorsTest {
    private val fixtures: File = sharedFixtures()

    @Test
    fun archiveReaderAgreesWithTheSharedFixtures() {
        val failures = ArrayList<String>()
        for (element in load("zip-cases.json").getValue("cases").jsonArray) {
            val case = element.jsonObject
            val name = case.string("name")
            val expect = case.getValue("expect").jsonObject
            val archiveFile = File(fixtures, "zip/$name.zip")
            assertTrue("missing fixture $archiveFile", archiveFile.isFile)
            if (expect["error"]?.jsonPrimitive?.booleanOrNull == true) {
                val rejected = runCatching { FontPackArchive(archiveFile).use { } }.exceptionOrNull()
                if (rejected !is IOException) failures += "$name: should have been rejected, got $rejected"
                continue
            }
            runCatching { checkArchive(name, archiveFile, expect) }
                .onFailure { failures += it.message ?: it.toString() }
        }
        assertTrue(failures.joinToString("\n"), failures.isEmpty())
    }

    private fun checkArchive(name: String, archiveFile: File, expect: JsonObject) {
        val expected = expect.getValue("entries").jsonArray.map { it.jsonObject }
        val extractFails = expect.stringList("extractFails")
        FontPackArchive(archiveFile).use { archive ->
            assertEquals("$name: entries", expected.map { it.string("name") }, archive.entries.map { it.name })
            for (entry in expected) {
                val entryName = entry.string("name")
                val actual = archive.entry(entryName) ?: error("$name: entry $entryName is missing")
                val content = entry["data"]
                if (content != null && entryName !in extractFails) {
                    val output = ByteArrayOutputStream()
                    archive.extract(actual, output)
                    assertArrayEquals("$name: $entryName", content.jsonPrimitive.content.toByteArray(), output.toByteArray())
                } else {
                    val failure = runCatching { archive.extract(actual, ByteArrayOutputStream()) }.exceptionOrNull()
                    assertTrue("$name: extracting $entryName should have failed, got $failure", failure is IOException)
                }
            }
        }
    }

    @Test
    fun archiveValidationAgreesWithTheSharedFixtures() {
        val root = load("archive-cases.json")
        val packs = root.getValue("packs").jsonObject.mapValues { vectorPack(it.value.jsonObject) }
        val failures = ArrayList<String>()
        for (element in root.getValue("cases").jsonArray) {
            val case = element.jsonObject
            val name = case.string("name")
            val pack = packs.getValue(case.stringOrNull("pack") ?: "default")
            val entries = case.getValue("entries").jsonArray.map { it.jsonPrimitive.content }
            val expect = case.getValue("expect").jsonObject
            val result = runCatching { OptionalFontCatalog.validateArchiveEntries(entries, pack) }
            val error = result.exceptionOrNull() as? OptionalFontCatalog.ArchiveError
            val expectedError = expect.stringOrNull("error")
            if (expectedError == null) {
                if (error != null) {
                    failures += "$name: should have been accepted, got $error"
                    continue
                }
                val validated = result.getOrThrow()
                assertEquals("$name: fonts", expect.stringList("fonts").toSet(), validated.fontEntries.keys)
                assertEquals("$name: license entry", expect.stringList("licenseEntry"), listOfNotNull(validated.licenseEntry))
            } else {
                if (error == null) {
                    failures += "$name: expected $expectedError, accepted"
                } else if (errorName(error) != expectedError || errorArgument(error) != expect.stringList("argument")) {
                    failures += "$name: expected $expectedError ${expect["argument"]}, got $error"
                }
            }
        }
        assertTrue(failures.joinToString("\n"), failures.isEmpty())
    }

    private fun errorName(error: OptionalFontCatalog.ArchiveError): String = when (error) {
        is OptionalFontCatalog.ArchiveError.Unavailable -> "unavailable"
        is OptionalFontCatalog.ArchiveError.UnsafeEntry -> "unsafeEntry"
        is OptionalFontCatalog.ArchiveError.UnexpectedFont -> "unexpectedFont"
        is OptionalFontCatalog.ArchiveError.DuplicateFont -> "duplicateFont"
        is OptionalFontCatalog.ArchiveError.MissingFonts -> "missingFonts"
        is OptionalFontCatalog.ArchiveError.MissingLicense -> "missingLicense"
        is OptionalFontCatalog.ArchiveError.DuplicateLicense -> "duplicateLicense"
    }

    private fun errorArgument(error: OptionalFontCatalog.ArchiveError): List<String> = when (error) {
        is OptionalFontCatalog.ArchiveError.Unavailable -> listOf(error.packId)
        is OptionalFontCatalog.ArchiveError.UnsafeEntry -> listOf(error.entry)
        is OptionalFontCatalog.ArchiveError.UnexpectedFont -> listOf(error.fileName)
        is OptionalFontCatalog.ArchiveError.DuplicateFont -> listOf(error.fileName)
        is OptionalFontCatalog.ArchiveError.MissingFonts -> error.fileNames
        is OptionalFontCatalog.ArchiveError.MissingLicense -> listOf(error.fileName)
        is OptionalFontCatalog.ArchiveError.DuplicateLicense -> listOf(error.fileName)
    }

    private fun vectorPack(definition: JsonObject): OptionalFontCatalog.Pack {
        val license = definition["license"]?.takeUnless { it is JsonNull }?.jsonObject
        return OptionalFontCatalog.Pack(
            id = definition.string("id"),
            styleId = definition.string("styleId"),
            displayName = definition.string("displayName"),
            assetName = definition.string("assetName"),
            sha256 = definition.string("sha256"),
            licenseName = license?.string("name"),
            licenseUrl = license?.string("url"),
            licenseFileName = license?.stringList("fileName")?.singleOrNull(),
            files = definition.getValue("files").jsonArray.map { element ->
                val file = element.jsonObject
                OptionalFontCatalog.FontFile(
                    displayName = file.string("displayName"),
                    fileName = file.string("fileName"),
                    postScriptName = file.getValue("postScriptNames").jsonArray.first().jsonPrimitive.content,
                )
            },
            unavailableReason = definition.stringList("unavailableReason")?.singleOrNull(),
        )
    }

    @Test
    fun postScriptNameReaderAgreesWithTheSharedFixtures() {
        val failures = ArrayList<String>()
        for (element in load("font-cases.json").getValue("cases").jsonArray) {
            val case = element.jsonObject
            val file = File(fixtures, "fonts/${case.string("file")}")
            assertTrue("missing fixture $file", file.isFile)
            val expected = case.stringList("postScriptName")?.singleOrNull()
            val actual = FontNameReader.postScriptName(file)
            if (actual != expected) failures += "${case.string("file")}: expected $expected, got $actual"
        }
        assertTrue(failures.joinToString("\n"), failures.isEmpty())
    }

    /** 1.7.2 Release 上的真实字体包（三个共约 190 MB，不入库）：目录用环境变量
     *  MARKLEAF_FONTPACK_DIR 指定，没设就跳过。摘要、条目清单、每个字体的 PostScript 名称都按清单
     *  过一遍，走的是安装时的同一段代码。 */
    @Test
    fun realReleasePacksMatchTheCatalog() {
        val directory = System.getenv("MARKLEAF_FONTPACK_DIR")?.takeIf { it.isNotBlank() }
        assumeTrue("set MARKLEAF_FONTPACK_DIR to the folder holding the release font packs", directory != null)
        val failures = ArrayList<String>()
        for (pack in OptionalFontCatalog.packs) {
            val file = File(directory!!, pack.assetName)
            if (!file.isFile) {
                failures += "${pack.assetName}: missing"
                continue
            }
            val digest = sha256(file)
            if (!OptionalFontCatalog.validatesSha256(digest, pack)) {
                failures += "${pack.assetName}: digest $digest, catalog says ${pack.sha256}"
                continue
            }
            try {
                FontPackArchive(file).use { archive ->
                    val validated =
                        OptionalFontCatalog.validateArchiveEntries(archive.entries.map { it.name }, pack)
                    for ((fileName, entryName) in validated.fontEntries) {
                        val temp = File.createTempFile("markleaf-font-check", null)
                        try {
                            temp.outputStream().use {
                                archive.extract(archive.entry(entryName) ?: error("$entryName is missing"), it)
                            }
                            val actual = FontNameReader.postScriptName(temp)
                            val expected = pack.files.single { it.fileName == fileName }.postScriptName
                            if (actual != expected) failures += "${pack.assetName}/$fileName: expected $expected, got $actual"
                        } finally {
                            temp.delete()
                        }
                    }
                }
            } catch (error: Exception) {
                failures += "${pack.assetName}: $error"
            }
        }
        assertTrue(failures.joinToString("\n"), failures.isEmpty())
    }

    private fun sha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(1 shl 16)
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                digest.update(buffer, 0, read)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    private fun load(name: String): JsonObject =
        Json.parseToJsonElement(File(fixtures, name).readText()).jsonObject

    private fun JsonObject.string(key: String): String = getValue(key).jsonPrimitive.content

    private fun JsonObject.stringOrNull(key: String): String? =
        this[key]?.takeUnless { it is JsonNull }?.jsonPrimitive?.content

    /** JSON 的字符串或字符串数组；null 或缺省时是空列表。 */
    private fun JsonObject.stringList(key: String): List<String> {
        val value = this[key] ?: return emptyList()
        if (value is JsonNull) return emptyList()
        return when (value) {
            is kotlinx.serialization.json.JsonArray -> value.map { it.jsonPrimitive.content }
            else -> listOf(value.jsonPrimitive.content)
        }
    }

    companion object {
        /** 样本在仓库根目录的 tests/fixtures/optional-fonts 下。单元测试的工作目录是
         *  apps/android/app，往上找到仓库根为止；找不到说明不是完整的仓库签出。 */
        fun sharedFixtures(): File =
            generateSequence(File(System.getProperty("user.dir")).absoluteFile) { it.parentFile }
                .take(8)
                .map { File(it, "tests/fixtures/optional-fonts") }
                .firstOrNull { it.isDirectory }
                ?: error("tests/fixtures/optional-fonts not found from ${System.getProperty("user.dir")}")
    }
}
