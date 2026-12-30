package com.sc6531emu

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.io.File

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ProfilesSheet(
    profiles: List<EmuProfile>,
    activeIndex: Int,
    builtInKeymaps: List<Pair<String, KeymapData>>,
    onSelectProfile: (Int) -> Unit,
    onUpdateProfile: (Int, EmuProfile) -> Unit,
    onImportFile: (slotPrefix: String, uri: Uri, onDone: (String) -> Unit) -> Unit,
    onImportKeymap: (uri: Uri, onDone: (String) -> Unit) -> Unit,
    onApplyKeymapLive: (specOrContent: String, chip: Int) -> String?,
    onBootActive: () -> Unit,
    onDismiss: () -> Unit,
) {
    val active = profiles.getOrNull(activeIndex) ?: return
    var statusMsg by remember { mutableStateOf<String?>(null) }

    val flashPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            onImportFile("flash", uri) { path ->
                onUpdateProfile(activeIndex, active.copy(flashPath = path))
                statusMsg = "Selected flash: ${File(path).name}"
            }
        }
    }
    val sdbootPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            onImportFile("sdboot1", uri) { path ->
                onUpdateProfile(activeIndex, active.copy(sdboot1Path = path))
                statusMsg = "Selected sdboot1: ${File(path).name}"
            }
        }
    }
    val fpmenuPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            onImportFile("fpmenu", uri) { path ->
                onUpdateProfile(activeIndex, active.copy(fpmenuPath = path))
                statusMsg = "Selected fpmenu/fpdoom: ${File(path).name}"
            }
        }
    }
    val sdPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            onImportFile("sd", uri) { path ->
                onUpdateProfile(activeIndex, active.copy(sdImagePath = path))
                statusMsg = "Selected SD image: ${File(path).name}"
            }
        }
    }
    val keymapPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            onImportKeymap(uri) { rawContent ->
                val err = onApplyKeymapLive(rawContent, active.chip)
                if (err == null) {
                    onUpdateProfile(activeIndex, active.copy(keymapSpec = "custom", customKeymapContent = rawContent))
                    statusMsg = "Imported & applied custom keymap live"
                } else {
                    statusMsg = "Keymap error: $err"
                }
            }
        }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = Color(0xFF171A20),
        contentColor = Color(0xFFE6E9EF),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 18.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("Profiles & Storage", fontSize = 18.sp, fontWeight = FontWeight.SemiBold)

            // Profile selector row
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                profiles.forEachIndexed { idx, p ->
                    FilterChip(
                        selected = idx == activeIndex,
                        onClick = { onSelectProfile(idx) },
                        label = { Text(p.name, fontSize = 11.sp, maxLines = 1) },
                    )
                }
            }

            HorizontalDivider(color = Color(0xFF262C36))

            // Boot mode
            Text("Boot Mode", fontSize = 12.sp, color = Color(0xFF8E98A8))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = active.mode == NativeCore.MODE_STAGE1,
                    onClick = { onUpdateProfile(activeIndex, active.copy(mode = NativeCore.MODE_STAGE1)) },
                    label = { Text("Stage 1 (Bare Metal)") },
                )
                FilterChip(
                    selected = active.mode == NativeCore.MODE_STAGE2,
                    onClick = { onUpdateProfile(activeIndex, active.copy(mode = NativeCore.MODE_STAGE2)) },
                    label = { Text("Stage 2 (MOCOR)") },
                )
            }

            // Chip variant
            Text("Chip", fontSize = 12.sp, color = Color(0xFF8E98A8))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = active.chip == NativeCore.CHIP_SC6531E,
                    onClick = { onUpdateProfile(activeIndex, active.copy(chip = NativeCore.CHIP_SC6531E)) },
                    label = { Text("SC6531E") },
                )
                FilterChip(
                    selected = active.chip == NativeCore.CHIP_SC6531BA,
                    onClick = { onUpdateProfile(activeIndex, active.copy(chip = NativeCore.CHIP_SC6531BA)) },
                    label = { Text("SC6531BA / DA") },
                )
            }

            // Keymap preset + live hot-reload
            Text("Keymap (applies live)", fontSize = 12.sp, color = Color(0xFF8E98A8))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                builtInKeymaps.forEach { (id, km) ->
                    FilterChip(
                        selected = active.keymapSpec == id,
                        onClick = {
                            val err = onApplyKeymapLive(id, active.chip)
                            if (err == null) {
                                onUpdateProfile(activeIndex, active.copy(keymapSpec = id, customKeymapContent = null))
                                statusMsg = "Switched keymap to ${km.name}"
                            } else {
                                statusMsg = "Keymap error: $err"
                            }
                        },
                        label = { Text(id.uppercase(), fontSize = 11.sp) },
                    )
                }
                OutlinedButton(onClick = { keymapPicker.launch(arrayOf("*/*")) }) {
                    Text("Import JSON/TOML", fontSize = 11.sp)
                }
            }

            HorizontalDivider(color = Color(0xFF262C36))

            // SAF file pickers
            Text("Files (SAF, read-only copy)", fontSize = 12.sp, color = Color(0xFF8E98A8))
            SafPickerRow("flash.bin", active.flashPath) { flashPicker.launch(arrayOf("*/*")) }
            SafPickerRow("sdboot1.bin (opt)", active.sdboot1Path) { sdbootPicker.launch(arrayOf("*/*")) }
            SafPickerRow("fpmenu / fpdoom (opt)", active.fpmenuPath) { fpmenuPicker.launch(arrayOf("*/*")) }
            SafPickerRow("SD image .img (opt)", active.sdImagePath) { sdPicker.launch(arrayOf("*/*")) }

            if (statusMsg != null) {
                Text(statusMsg!!, color = Color(0xFF9AE6B4), fontSize = 12.sp)
            }

            Spacer(Modifier.height(4.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.End,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TextButton(onClick = onDismiss) { Text("Close") }
                Button(onClick = {
                    onBootActive()
                    onDismiss()
                }) {
                    Text("Boot / Reboot")
                }
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}

@Composable
private fun SafPickerRow(label: String, path: String?, onPick: () -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 8.dp)) {
            Text(label, fontSize = 13.sp, color = Color(0xFFE6E9EF))
            Text(
                text = path?.let { File(it).name } ?: "Not set",
                fontSize = 11.sp,
                color = if (path != null) Color(0xFF9AE6B4) else Color(0xFF6D7787),
                maxLines = 1,
            )
        }
        OutlinedButton(onClick = onPick) {
            Text("Choose…", fontSize = 12.sp)
        }
    }
}
