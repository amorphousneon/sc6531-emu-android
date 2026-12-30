package com.sc6531emu

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import androidx.compose.runtime.Immutable
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.UUID

@Immutable
data class KeyCell(
    val row: Int,
    val col: Int,
    val label: String,
    val scCode: Int?,
    val hostKey: String? = null,
) {
    /** SC6531E/BA hardware `KPD_KEY_STATUS` encoding: `(col << 4) | row`. */
    val hwCode: Int get() = ((col and 0x07) shl 4) or (row and 0x07)
}

@Immutable
data class KeymapData(
    val name: String,
    val rows: Int,
    val cols: Int,
    val cells: List<KeyCell>,
) {
    fun hwCodeForSc(scCode: Int): Int? =
        cells.firstOrNull { it.scCode == scCode }?.hwCode

    fun cellForSc(scCode: Int): KeyCell? =
        cells.firstOrNull { it.scCode == scCode }

    fun cellAt(row: Int, col: Int): KeyCell? =
        cells.firstOrNull { it.row == row && it.col == col }

    /** Return `(row, col)` matrix positions that have more than one mapped entry. */
    fun conflictingMatrixSlots(): Set<Pair<Int, Int>> {
        val counts = mutableMapOf<Pair<Int, Int>, Int>()
        for (cell in cells) {
            if (cell.scCode != null) {
                val key = cell.row to cell.col
                counts[key] = (counts[key] ?: 0) + 1
            }
        }
        return counts.filterValues { it > 1 }.keys
    }

    /** Return duplicate `sc_code` values mapped to more than one matrix cell. */
    fun conflictingScCodes(): Set<Int> {
        val counts = mutableMapOf<Int, Int>()
        for (cell in cells) {
            val sc = cell.scCode ?: continue
            counts[sc] = (counts[sc] ?: 0) + 1
        }
        return counts.filterValues { it > 1 }.keys
    }

    /**
     * Update or move the mapping for a logical button identified by [oldScCode].
     * Preserves all other cells, expands `rows`/`cols` (up to 8×8) if needed, and
     * allows deliberate conflicts to be stored so the editor can highlight them clearly.
     */
    fun withButtonUpdated(
        oldScCode: Int,
        newRow: Int,
        newCol: Int,
        newScCode: Int?,
        newLabel: String,
        newHostKey: String?,
        allowConflictAtTarget: Boolean = false,
    ): KeymapData {
        val clampedRow = newRow.coerceIn(0, 7)
        val clampedCol = newCol.coerceIn(0, 7)
        val nextRows = maxOf(rows, clampedRow + 1).coerceIn(1, 8)
        val nextCols = maxOf(cols, clampedCol + 1).coerceIn(1, 8)

        val remaining = cells.filterNot { it.scCode == oldScCode }.toMutableList()
        if (!allowConflictAtTarget) {
            remaining.removeAll { it.row == clampedRow && it.col == clampedCol && it.scCode == null }
        }
        if (newScCode != null) {
            remaining.add(
                KeyCell(
                    row = clampedRow,
                    col = clampedCol,
                    label = newLabel.ifBlank { "0x${newScCode.toString(16).uppercase().padStart(2, '0')}" },
                    scCode = newScCode and 0xFF,
                    hostKey = newHostKey?.trim()?.ifBlank { null },
                )
            )
        }
        return copy(rows = nextRows, cols = nextCols, cells = remaining)
    }

    /**
     * Serialize to the exact JSON schema expected by Rust `KeymapProfile`:
     * `{ "name": "...", "rows": R, "cols": C, "cells": [[{label, sc_code, host_key}|null, ...], ...] }`.
     * Note: if two edited buttons share a `(row, col)` slot, the last entry wins in the matrix JSON.
     */
    fun toJsonString(): String {
        val rCount = rows.coerceIn(1, 8)
        val cCount = cols.coerceIn(1, 8)
        val grid = Array(rCount) { arrayOfNulls<KeyCell>(cCount) }
        for (cell in cells) {
            if (cell.row in 0 until rCount && cell.col in 0 until cCount && cell.scCode != null) {
                grid[cell.row][cell.col] = cell
            }
        }
        val root = JSONObject()
        root.put("name", name.ifBlank { "Custom Keymap" })
        root.put("rows", rCount)
        root.put("cols", cCount)
        val cellsArr = JSONArray()
        for (r in 0 until rCount) {
            val rowArr = JSONArray()
            for (c in 0 until cCount) {
                val cell = grid[r][c]
                if (cell == null) {
                    rowArr.put(JSONObject.NULL)
                } else {
                    rowArr.put(JSONObject().apply {
                        put("label", cell.label)
                        put("sc_code", cell.scCode)
                        if (cell.hostKey != null) {
                            put("host_key", cell.hostKey)
                        } else {
                            put("host_key", JSONObject.NULL)
                        }
                    })
                }
            }
            cellsArr.put(rowArr)
        }
        root.put("cells", cellsArr)
        return root.toString(2)
    }

    companion object {
        fun fromJson(json: String): KeymapData? = runCatching {
            val obj = JSONObject(json)
            if (obj.has("error")) return null
            val name = obj.optString("name", "Keymap")
            val rows = obj.optInt("rows", 5).coerceIn(1, 8)
            val cols = obj.optInt("cols", 8).coerceIn(1, 8)
            val list = mutableListOf<KeyCell>()
            val cellsArr = obj.optJSONArray("cells")
            if (cellsArr != null) {
                for (r in 0 until cellsArr.length()) {
                    val rowArr = cellsArr.optJSONArray(r) ?: continue
                    for (c in 0 until rowArr.length()) {
                        val cell = rowArr.optJSONObject(c) ?: continue
                        val sc = if (cell.isNull("sc_code")) null else cell.optInt("sc_code")
                        val hk = if (cell.isNull("host_key")) null else cell.optString("host_key").ifBlank { null }
                        list.add(KeyCell(r, c, cell.optString("label", ""), sc, hk))
                    }
                }
            }
            KeymapData(name, rows, cols, list)
        }.getOrNull()

        fun parsePresetList(json: String): List<Pair<String, KeymapData>> = runCatching {
            val arr = JSONArray(json)
            buildList {
                for (i in 0 until arr.length()) {
                    val entry = arr.getJSONObject(i)
                    val id = entry.getString("id")
                    val km = fromJson(entry.getJSONObject("profile").toString()) ?: continue
                    add(id to km)
                }
            }
        }.getOrDefault(emptyList())
    }
}

@Immutable
data class EmuProfile(
    val id: String = UUID.randomUUID().toString(),
    val name: String,
    val mode: Int = NativeCore.MODE_STAGE2,
    val chip: Int = NativeCore.CHIP_SC6531E,
    val keymapSpec: String = "sc6531e",
    val customKeymapContent: String? = null,
    val flashPath: String? = null,
    val sdboot1Path: String? = null,
    val fpmenuPath: String? = null,
    val sdImagePath: String? = null,
    val realtimeSyst: Boolean = true,
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("id", id)
        put("name", name)
        put("mode", mode)
        put("chip", chip)
        put("keymapSpec", keymapSpec)
        put("customKeymapContent", customKeymapContent)
        put("flashPath", flashPath)
        put("sdboot1Path", sdboot1Path)
        put("fpmenuPath", fpmenuPath)
        put("sdImagePath", sdImagePath)
        put("realtimeSyst", realtimeSyst)
    }

    companion object {
        fun fromJson(obj: JSONObject): EmuProfile = EmuProfile(
            id = obj.optString("id", UUID.randomUUID().toString()),
            name = obj.optString("name", "Profile"),
            mode = obj.optInt("mode", NativeCore.MODE_STAGE2),
            chip = obj.optInt("chip", NativeCore.CHIP_SC6531E),
            keymapSpec = obj.optString("keymapSpec", "sc6531e"),
            customKeymapContent = obj.optString("customKeymapContent").ifBlank { null },
            flashPath = obj.optString("flashPath").ifBlank { null },
            sdboot1Path = obj.optString("sdboot1Path").ifBlank { null },
            fpmenuPath = obj.optString("fpmenuPath").ifBlank { null },
            sdImagePath = obj.optString("sdImagePath").ifBlank { null },
            realtimeSyst = obj.optBoolean("realtimeSyst", true),
        )

        fun defaultProfiles(): List<EmuProfile> = listOf(
            EmuProfile(
                name = "Stage 1: fpdoom",
                mode = NativeCore.MODE_STAGE1,
                chip = NativeCore.CHIP_SC6531E,
                keymapSpec = "sc6531e",
            ),
            EmuProfile(
                name = "Stage 2: itel i2163 (E)",
                mode = NativeCore.MODE_STAGE2,
                chip = NativeCore.CHIP_SC6531E,
                keymapSpec = "sc6531e",
            ),
            EmuProfile(
                name = "Stage 2: MIXX (BA)",
                mode = NativeCore.MODE_STAGE2,
                chip = NativeCore.CHIP_SC6531BA,
                keymapSpec = "mixx",
            ),
        )
    }
}

@Immutable
data class CustomKeymapEntry(
    val fileName: String,
    val displayName: String,
    val path: String,
    val sizeBytes: Long,
)

@Immutable
data class SdImageEntry(
    val fileName: String,
    val path: String,
    val sizeBytes: Long,
)

class ProfileRepository(private val context: Context) {
    private val file = File(context.filesDir, "profiles.json")
    private val saveLock = Any()
    private val prefs = context.getSharedPreferences("sc6531emu_prefs", Context.MODE_PRIVATE)
    private val romsDir = File(context.filesDir, "roms").apply { mkdirs() }
    val keymapsDir = File(context.filesDir, "keymaps").apply { mkdirs() }
    val sdImagesDir = File(context.filesDir, "sd_images").apply { mkdirs() }

    fun load(): Pair<Int, List<EmuProfile>> {
        if (!file.isFile) return 0 to EmuProfile.defaultProfiles()
        return runCatching {
            val root = JSONObject(file.readText())
            val activeId = root.optString("activeId").ifBlank { null }
            val activeIdx = root.optInt("active", 0)
            val arr = root.optJSONArray("profiles") ?: return 0 to EmuProfile.defaultProfiles()
            val list = buildList {
                for (i in 0 until arr.length()) {
                    add(EmuProfile.fromJson(arr.getJSONObject(i)))
                }
            }
            if (list.isEmpty()) {
                0 to EmuProfile.defaultProfiles()
            } else {
                val resolved = activeId?.let { id -> list.indexOfFirst { it.id == id }.takeIf { it >= 0 } }
                    ?: activeIdx.coerceIn(0, list.lastIndex)
                resolved to list
            }
        }.getOrElse { 0 to EmuProfile.defaultProfiles() }
    }

    fun save(activeIndex: Int, profiles: List<EmuProfile>) {
        if (profiles.isEmpty()) return
        val clamped = activeIndex.coerceIn(0, profiles.lastIndex)
        val root = JSONObject().apply {
            put("active", clamped)
            put("activeId", profiles[clamped].id)
            put("profiles", JSONArray().apply { profiles.forEach { put(it.toJson()) } })
        }
        val text = root.toString(2)
        synchronized(saveLock) {
            val tmp = File(file.parentFile, "${file.name}.tmp")
            tmp.writeText(text)
            if (!tmp.renameTo(file)) {
                file.writeText(text)
                tmp.delete()
            }
        }
    }

    fun loadSplitRatio(): Float =
        prefs.getFloat(KEY_SPLIT_RATIO, DEFAULT_SPLIT_RATIO).coerceIn(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO)

    fun saveSplitRatio(ratio: Float) {
        prefs.edit().putFloat(KEY_SPLIT_RATIO, ratio.coerceIn(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO)).apply()
    }

    fun listCustomKeymapEntries(): List<CustomKeymapEntry> =
        keymapsDir.listFiles { f ->
            f.isFile && (f.name.endsWith(".json", true) || f.name.endsWith(".toml", true))
        }?.sortedBy { it.name.lowercase() }?.map { f ->
            val display = runCatching {
                if (f.name.endsWith(".json", true)) {
                    JSONObject(f.readText()).optString("name").ifBlank { f.nameWithoutExtension }
                } else {
                    f.nameWithoutExtension
                }
            }.getOrDefault(f.nameWithoutExtension)
            CustomKeymapEntry(
                fileName = f.name,
                displayName = display,
                path = f.absolutePath,
                sizeBytes = f.length(),
            )
        } ?: emptyList()

    fun sanitizeKeymapFileName(rawName: String): String {
        val safeBase = rawName.trim()
            .replace(Regex("[^a-zA-Z0-9._-]"), "_")
            .trim('_', '.')
            .ifBlank { "custom_keymap" }
        val withoutExt = safeBase.removeSuffix(".json").removeSuffix(".JSON")
            .removeSuffix(".toml").removeSuffix(".TOML")
            .ifBlank { "custom_keymap" }
        val guarded = if (withoutExt.lowercase() in BUILT_IN_KEYMAP_IDS) "${withoutExt}_custom" else withoutExt
        return "$guarded.json"
    }

    fun uniqueCustomKeymapFileName(rawName: String): String {
        val initial = sanitizeKeymapFileName(rawName)
        if (!File(keymapsDir, initial).exists()) return initial
        val stem = initial.removeSuffix(".json")
        var n = 2
        while (true) {
            val cand = "${stem}_$n.json"
            if (!File(keymapsDir, cand).exists()) return cand
            n++
        }
    }

    fun saveCustomKeymap(rawName: String, jsonText: String, exactFileName: String? = null): File {
        val fileName = exactFileName?.let { File(it).name }?.takeIf {
            it.endsWith(".json", true)
        } ?: sanitizeKeymapFileName(rawName)
        val dest = File(keymapsDir, fileName)
        synchronized(saveLock) {
            val tmp = File(keymapsDir, "$fileName.tmp")
            tmp.writeText(jsonText)
            if (!tmp.renameTo(dest)) {
                dest.writeText(jsonText)
                tmp.delete()
            }
        }
        return dest
    }

    fun duplicateCustomKeymap(baseName: String, keymap: KeymapData): Pair<File, String> {
        val uniqueFile = uniqueCustomKeymapFileName("${baseName}_copy")
        val nextName = uniqueFile.removeSuffix(".json")
        val json = keymap.copy(name = nextName).toJsonString()
        val saved = saveCustomKeymap(nextName, json, exactFileName = uniqueFile)
        return saved to json
    }

    fun renameCustomKeymap(oldFileName: String, newRawName: String): Pair<File, String>? {
        val oldFile = File(keymapsDir, File(oldFileName).name)
        if (!oldFile.isFile) return null
        val newFileName = sanitizeKeymapFileName(newRawName)
        val newFile = File(keymapsDir, newFileName)
        val newDisplay = newRawName.trim().ifBlank { newFile.nameWithoutExtension }
        val updatedJson = if (oldFile.name.endsWith(".json", true)) {
            runCatching {
                val obj = JSONObject(oldFile.readText())
                obj.put("name", newDisplay)
                obj.toString(2)
            }.getOrElse { oldFile.readText() }
        } else {
            oldFile.readText()
        }
        synchronized(saveLock) {
            if (oldFile.absolutePath == newFile.absolutePath) {
                newFile.writeText(updatedJson)
            } else {
                val target = if (newFile.exists()) File(keymapsDir, uniqueCustomKeymapFileName(newDisplay)) else newFile
                target.writeText(updatedJson)
                oldFile.delete()
                return target to updatedJson
            }
        }
        return newFile to updatedJson
    }

    fun readCustomKeymapText(fileName: String): String? {
        val target = File(keymapsDir, File(fileName).name)
        return if (target.isFile) runCatching { target.readText() }.getOrNull() else null
    }

    fun deleteCustomKeymap(fileName: String): Boolean {
        val target = File(keymapsDir, File(fileName).name)
        return target.isFile && target.delete()
    }

    fun listSdImageEntries(): List<SdImageEntry> =
        sdImagesDir.listFiles { f ->
            f.isFile && f.name.endsWith(".img", true)
        }?.sortedBy { it.name.lowercase() }?.map { f ->
            SdImageEntry(fileName = f.name, path = f.absolutePath, sizeBytes = f.length())
        } ?: emptyList()

    fun deleteSdImage(fileName: String): Boolean {
        val target = File(sdImagesDir, File(fileName).name)
        return target.isFile && target.delete()
    }

    fun exportFileToSaf(sourceFile: File, destUri: Uri) {
        context.contentResolver.openOutputStream(destUri)?.use { output ->
            sourceFile.inputStream().use { input -> input.copyTo(output, bufferSize = 64 * 1024) }
        } ?: error("Cannot open destination file for export")
    }

    /** Copy a SAF document read-only into app-private `filesDir/roms/`. */
    fun importSafFile(uri: Uri, slotPrefix: String): String {
        val displayName = resolveDisplayName(uri) ?: "${slotPrefix}.bin"
        val safeName = displayName.replace(Regex("[^a-zA-Z0-9._-]"), "_")
        val dest = File(romsDir, "${slotPrefix}_$safeName")
        context.contentResolver.openInputStream(uri)?.use { input ->
            dest.outputStream().use { output -> input.copyTo(output) }
        } ?: error("Cannot open selected file")
        return dest.absolutePath
    }

    fun readSafText(uri: Uri): String =
        context.contentResolver.openInputStream(uri)?.bufferedReader()?.use { it.readText() }
            ?: error("Cannot read keymap file")

    fun resolveDisplayName(uri: Uri): String? =
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor ->
                if (cursor.moveToFirst()) cursor.getString(0) else null
            }

    fun resolveFileSize(uri: Uri): Long =
        context.contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)
            ?.use { cursor ->
                if (cursor.moveToFirst() && !cursor.isNull(0)) cursor.getLong(0) else 0L
            } ?: 0L

    companion object {
        val BUILT_IN_KEYMAP_IDS = setOf("sc6531e", "ipro", "mixx", "i2163", "itel", "sc6531ba", "ba", "da", "e")
        const val KEY_SPLIT_RATIO = "lcd_split_ratio"
        const val DEFAULT_SPLIT_RATIO = 0.40f
        const val MIN_SPLIT_RATIO = 0.22f
        const val MAX_SPLIT_RATIO = 0.62f
    }
}
