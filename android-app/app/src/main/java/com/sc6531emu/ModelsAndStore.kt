package com.sc6531emu

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.UUID

data class KeyCell(
    val row: Int,
    val col: Int,
    val label: String,
    val scCode: Int?,
) {
    /** SC6531E/BA hardware `KPD_KEY_STATUS` encoding: `(col << 4) | row`. */
    val hwCode: Int get() = ((col and 0x07) shl 4) or (row and 0x07)
}

data class KeymapData(
    val name: String,
    val rows: Int,
    val cols: Int,
    val cells: List<KeyCell>,
) {
    fun hwCodeForSc(scCode: Int): Int? =
        cells.firstOrNull { it.scCode == scCode }?.hwCode

    companion object {
        fun fromJson(json: String): KeymapData? = runCatching {
            val obj = JSONObject(json)
            if (obj.has("error")) return null
            val name = obj.optString("name", "Keymap")
            val rows = obj.optInt("rows", 5)
            val cols = obj.optInt("cols", 8)
            val list = mutableListOf<KeyCell>()
            val cellsArr = obj.optJSONArray("cells")
            if (cellsArr != null) {
                for (r in 0 until cellsArr.length()) {
                    val rowArr = cellsArr.optJSONArray(r) ?: continue
                    for (c in 0 until rowArr.length()) {
                        val cell = rowArr.optJSONObject(c) ?: continue
                        val sc = if (cell.isNull("sc_code")) null else cell.optInt("sc_code")
                        list.add(KeyCell(r, c, cell.optString("label", ""), sc))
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

class ProfileRepository(private val context: Context) {
    private val file = File(context.filesDir, "profiles.json")
    private val romsDir = File(context.filesDir, "roms").apply { mkdirs() }

    fun load(): Pair<Int, List<EmuProfile>> {
        if (!file.isFile) return 0 to EmuProfile.defaultProfiles()
        return runCatching {
            val root = JSONObject(file.readText())
            val active = root.optInt("active", 0)
            val arr = root.optJSONArray("profiles") ?: return 0 to EmuProfile.defaultProfiles()
            val list = buildList {
                for (i in 0 until arr.length()) {
                    add(EmuProfile.fromJson(arr.getJSONObject(i)))
                }
            }
            if (list.isEmpty()) 0 to EmuProfile.defaultProfiles()
            else active.coerceIn(0, list.lastIndex) to list
        }.getOrElse { 0 to EmuProfile.defaultProfiles() }
    }

    fun save(activeIndex: Int, profiles: List<EmuProfile>) {
        val root = JSONObject().apply {
            put("active", activeIndex.coerceIn(0, (profiles.size - 1).coerceAtLeast(0)))
            put("profiles", JSONArray().apply { profiles.forEach { put(it.toJson()) } })
        }
        file.writeText(root.toString(2))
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

    private fun resolveDisplayName(uri: Uri): String? =
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor ->
                if (cursor.moveToFirst()) cursor.getString(0) else null
            }
}
