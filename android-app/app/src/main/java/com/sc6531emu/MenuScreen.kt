package com.sc6531emu

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.InsertDriveFile
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.AttachFile
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.CreateNewFolder
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.DriveFileRenameOutline
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.FolderOpen
import androidx.compose.material.icons.filled.Save
import androidx.compose.material.icons.filled.SdStorage
import androidx.compose.material.icons.filled.Upload
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.ExposedDropdownMenuDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MenuAnchorType
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.Locale

private enum class MenuTab(val title: String) {
    PROFILES("Profiles"),
    KEYMAP("Keymap Editor"),
    SD_BUILDER("SD Builder"),
}

@Immutable
private sealed class KeymapOption(val key: String, val label: String, val isBuiltIn: Boolean) {
    @Immutable
    class BuiltIn(val id: String, val data: KeymapData) : KeymapOption("builtin:$id", "${id.uppercase(Locale.ROOT)} (Built-in)", true)
    @Immutable
    class Custom(val entry: CustomKeymapEntry) : KeymapOption("custom:${entry.fileName}", entry.displayName, false)
}

/**
 * Full-screen Hamburger Menu window housing ALL configuration tools in one place:
 * Profiles & Storage, Visual Keymap Editor, and Pure-Kotlin MBR+FAT32 SD Image Builder.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MenuScreen(
    profiles: List<EmuProfile>,
    activeIndex: Int,
    builtInKeymaps: List<Pair<String, KeymapData>>,
    activeKeymap: KeymapData,
    repo: ProfileRepository,
    onSelectProfile: (Int) -> Unit,
    onUpdateProfile: (Int, EmuProfile) -> Unit,
    onCreateProfile: (String) -> Unit,
    onDuplicateProfile: (Int) -> Unit,
    onDeleteProfile: (Int) -> Unit,
    onImportFile: (slotPrefix: String, uri: Uri, onDone: (String) -> Unit) -> Unit,
    onImportKeymap: (uri: Uri, onDone: (String) -> Unit) -> Unit,
    onApplyKeymapLive: (specOrContent: String, chip: Int) -> String?,
    onBootActive: () -> Unit,
    onClose: () -> Unit,
) {
    val active = profiles.getOrNull(activeIndex) ?: return
    val cs = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    var selectedTab by remember { mutableIntStateOf(0) }

    // Async cached directory listings loaded off the main thread (never re-scanned on recomposition).
    var customKeymaps by remember { mutableStateOf<List<CustomKeymapEntry>>(emptyList()) }
    var sdImages by remember { mutableStateOf<List<SdImageEntry>>(emptyList()) }

    fun refreshCustomKeymaps() {
        scope.launch {
            val loaded = withContext(Dispatchers.IO) { repo.listCustomKeymapEntries() }
            customKeymaps = loaded
        }
    }

    fun refreshSdImages() {
        scope.launch {
            val loaded = withContext(Dispatchers.IO) { repo.listSdImageEntries() }
            sdImages = loaded
        }
    }

    LaunchedEffect(repo) {
        val (kmList, sdList) = withContext(Dispatchers.IO) {
            repo.listCustomKeymapEntries() to repo.listSdImageEntries()
        }
        customKeymaps = kmList
        sdImages = sdList
    }

    val keymapOptions = remember(builtInKeymaps, customKeymaps) {
        buildList {
            builtInKeymaps.forEach { (id, km) -> add(KeymapOption.BuiltIn(id, km)) }
            customKeymaps.forEach { entry -> add(KeymapOption.Custom(entry)) }
        }
    }

    BackHandler(onBack = onClose)

    Scaffold(
        modifier = Modifier.fillMaxSize(),
        containerColor = cs.background,
        contentColor = cs.onBackground,
        contentWindowInsets = WindowInsets.safeDrawing,
        topBar = {
            TopAppBar(
                title = {
                    Column {
                        Text("Menu", fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                        Text(
                            text = active.name,
                            fontSize = 12.sp,
                            color = cs.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                },
                navigationIcon = {
                    IconButton(onClick = onClose) {
                        Icon(
                            imageVector = Icons.AutoMirrored.Filled.ArrowBack,
                            contentDescription = "Back",
                        )
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = cs.surface,
                    titleContentColor = cs.onSurface,
                    navigationIconContentColor = cs.onSurface,
                ),
            )
        },
    ) { innerPadding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding),
        ) {
            PrimaryTabRow(
                selectedTabIndex = selectedTab,
                containerColor = cs.surface,
                contentColor = cs.primary,
            ) {
                MenuTab.entries.forEachIndexed { idx, tab ->
                    Tab(
                        selected = selectedTab == idx,
                        onClick = { selectedTab = idx },
                        text = {
                            Text(
                                text = tab.title,
                                fontSize = 13.sp,
                                fontWeight = if (selectedTab == idx) FontWeight.SemiBold else FontWeight.Normal,
                                maxLines = 1,
                            )
                        },
                    )
                }
            }

            when (MenuTab.entries[selectedTab]) {
                MenuTab.PROFILES -> ProfilesTabContent(
                    profiles = profiles,
                    activeIndex = activeIndex,
                    active = active,
                    keymapOptions = keymapOptions,
                    repo = repo,
                    onSelectProfile = onSelectProfile,
                    onUpdateProfile = onUpdateProfile,
                    onCreateProfile = onCreateProfile,
                    onDuplicateProfile = onDuplicateProfile,
                    onDeleteProfile = onDeleteProfile,
                    onImportFile = onImportFile,
                    onImportKeymap = onImportKeymap,
                    onApplyKeymapLive = onApplyKeymapLive,
                    onRefreshCustomKeymaps = ::refreshCustomKeymaps,
                    onBootActive = {
                        onBootActive()
                        onClose()
                    },
                    onOpenKeymapTab = { selectedTab = MenuTab.KEYMAP.ordinal },
                    onOpenSdBuilderTab = { selectedTab = MenuTab.SD_BUILDER.ordinal },
                )

                MenuTab.KEYMAP -> KeymapEditorTabContent(
                    active = active,
                    activeIndex = activeIndex,
                    keymapOptions = keymapOptions,
                    activeKeymap = activeKeymap,
                    repo = repo,
                    onRefreshCustomKeymaps = ::refreshCustomKeymaps,
                    onApplyKeymapLive = onApplyKeymapLive,
                    onUpdateProfile = onUpdateProfile,
                )

                MenuTab.SD_BUILDER -> SdBuilderTabContent(
                    active = active,
                    activeIndex = activeIndex,
                    sdImages = sdImages,
                    repo = repo,
                    onRefreshImages = ::refreshSdImages,
                    onUpdateProfile = onUpdateProfile,
                )
            }
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Tab 1: Profiles & Storage                                                  */
/* -------------------------------------------------------------------------- */

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ProfilesTabContent(
    profiles: List<EmuProfile>,
    activeIndex: Int,
    active: EmuProfile,
    keymapOptions: List<KeymapOption>,
    repo: ProfileRepository,
    onSelectProfile: (Int) -> Unit,
    onUpdateProfile: (Int, EmuProfile) -> Unit,
    onCreateProfile: (String) -> Unit,
    onDuplicateProfile: (Int) -> Unit,
    onDeleteProfile: (Int) -> Unit,
    onImportFile: (slotPrefix: String, uri: Uri, onDone: (String) -> Unit) -> Unit,
    onImportKeymap: (uri: Uri, onDone: (String) -> Unit) -> Unit,
    onApplyKeymapLive: (specOrContent: String, chip: Int) -> String?,
    onRefreshCustomKeymaps: () -> Unit,
    onBootActive: () -> Unit,
    onOpenKeymapTab: () -> Unit,
    onOpenSdBuilderTab: () -> Unit,
) {
    val cs = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    var statusMsg by remember { mutableStateOf<String?>(null) }
    var statusIsError by remember { mutableStateOf(false) }

    var profileDropdownExpanded by remember { mutableStateOf(false) }
    var keymapDropdownExpanded by remember { mutableStateOf(false) }
    var profileEditMode by remember { mutableStateOf<String?>(null) } // "new" or "rename"
    var profileNameInput by remember { mutableStateOf("") }

    fun importSafAsync(slot: String, label: String, uri: Uri, apply: (String) -> EmuProfile) {
        scope.launch {
            statusIsError = false
            statusMsg = "Importing $label…"
            runCatching {
                withContext(Dispatchers.IO) {
                    var result = ""
                    onImportFile(slot, uri) { result = it }
                    result
                }
            }.onSuccess { path ->
                onUpdateProfile(activeIndex, apply(path))
                statusIsError = false
                statusMsg = "Loaded $label: ${File(path).name}"
            }.onFailure {
                statusIsError = true
                statusMsg = "Failed to import $label: ${it.message}"
            }
        }
    }

    val flashPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) importSafAsync("flash", "flash.bin", uri) { active.copy(flashPath = it) }
    }
    val sdbootPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) importSafAsync("sdboot1", "sdboot1.bin", uri) { active.copy(sdboot1Path = it) }
    }
    val fpmenuPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) importSafAsync("fpmenu", "fpmenu/fpdoom", uri) { active.copy(fpmenuPath = it) }
    }
    val sdPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) importSafAsync("sd", "SD image", uri) { active.copy(sdImagePath = it) }
    }
    val keymapPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            scope.launch {
                runCatching {
                    withContext(Dispatchers.IO) {
                        var raw = ""
                        onImportKeymap(uri) { raw = it }
                        val displayName = repo.resolveDisplayName(uri) ?: "imported_keymap"
                        raw to displayName
                    }
                }.onSuccess { (rawContent, displayName) ->
                    val err = onApplyKeymapLive(rawContent, active.chip)
                    if (err == null) {
                        val saved = withContext(Dispatchers.IO) {
                            repo.saveCustomKeymap(displayName, rawContent)
                        }
                        onUpdateProfile(
                            activeIndex,
                            active.copy(keymapSpec = saved.name, customKeymapContent = rawContent),
                        )
                        onRefreshCustomKeymaps()
                        statusIsError = false
                        statusMsg = "Imported & applied ${saved.name} live"
                    } else {
                        statusIsError = true
                        statusMsg = "Keymap error: $err"
                    }
                }.onFailure {
                    statusIsError = true
                    statusMsg = "Failed to read keymap: ${it.message}"
                }
            }
        }
    }

    val selectedKeymapLabel = remember(keymapOptions, active.keymapSpec, active.customKeymapContent) {
        keymapOptions.firstOrNull { opt ->
            when (opt) {
                is KeymapOption.BuiltIn -> active.keymapSpec.equals(opt.id, true) && active.customKeymapContent == null
                is KeymapOption.Custom -> active.keymapSpec == opt.entry.fileName
            }
        }?.label ?: if (active.customKeymapContent != null) "Custom (${active.keymapSpec})" else active.keymapSpec
    }

    val chipColors = FilterChipDefaults.filterChipColors(
        containerColor = cs.surfaceVariant,
        selectedContainerColor = cs.primaryContainer,
        labelColor = cs.onSurfaceVariant,
        selectedLabelColor = cs.onPrimaryContainer,
    )

    Column(modifier = Modifier.fillMaxSize()) {
        LazyColumn(
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(horizontal = 16.dp, vertical = 14.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item(key = "active_profile_card") {
                SectionCard(title = "Active Profile (${profiles.size} total)") {
                    ExposedDropdownMenuBox(
                        expanded = profileDropdownExpanded,
                        onExpandedChange = { profileDropdownExpanded = it },
                    ) {
                        OutlinedTextField(
                            value = active.name,
                            onValueChange = {},
                            readOnly = true,
                            singleLine = true,
                            label = { Text("Selected profile") },
                            trailingIcon = {
                                ExposedDropdownMenuDefaults.TrailingIcon(expanded = profileDropdownExpanded)
                            },
                            colors = ExposedDropdownMenuDefaults.outlinedTextFieldColors(),
                            modifier = Modifier
                                .menuAnchor(MenuAnchorType.PrimaryNotEditable)
                                .fillMaxWidth(),
                        )
                        ExposedDropdownMenu(
                            expanded = profileDropdownExpanded,
                            onDismissRequest = { profileDropdownExpanded = false },
                        ) {
                            profiles.forEachIndexed { idx, p ->
                                DropdownMenuItem(
                                    text = {
                                        Text(
                                            text = p.name,
                                            fontWeight = if (idx == activeIndex) FontWeight.SemiBold else FontWeight.Normal,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    },
                                    onClick = {
                                        profileDropdownExpanded = false
                                        onSelectProfile(idx)
                                    },
                                )
                            }
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        OutlinedButton(
                            onClick = {
                                profileEditMode = "new"
                                profileNameInput = "Custom Profile ${profiles.size + 1}"
                            },
                            contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(Icons.Default.Add, contentDescription = null, modifier = Modifier.size(15.dp))
                            Spacer(Modifier.width(4.dp))
                            Text("New", fontSize = 11.sp)
                        }
                        OutlinedButton(
                            onClick = {
                                onDuplicateProfile(activeIndex)
                                statusIsError = false
                                statusMsg = "Duplicated '${active.name}'"
                            },
                            contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(Icons.Default.ContentCopy, contentDescription = null, modifier = Modifier.size(14.dp))
                            Spacer(Modifier.width(4.dp))
                            Text("Copy", fontSize = 11.sp)
                        }
                        OutlinedButton(
                            onClick = {
                                profileEditMode = "rename"
                                profileNameInput = active.name
                            },
                            contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(Icons.Default.DriveFileRenameOutline, contentDescription = null, modifier = Modifier.size(15.dp))
                            Spacer(Modifier.width(4.dp))
                            Text("Edit", fontSize = 11.sp)
                        }
                        IconButton(
                            onClick = {
                                val deletedName = active.name
                                onDeleteProfile(activeIndex)
                                statusIsError = false
                                statusMsg = "Deleted '$deletedName'"
                            },
                            enabled = profiles.size > 1,
                        ) {
                            Icon(
                                Icons.Default.Delete,
                                contentDescription = "Delete profile",
                                tint = if (profiles.size > 1) cs.error else cs.onSurfaceVariant.copy(alpha = 0.4f),
                                modifier = Modifier.size(19.dp),
                            )
                        }
                    }

                    if (profileEditMode != null) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            OutlinedTextField(
                                value = profileNameInput,
                                onValueChange = { profileNameInput = it },
                                label = {
                                    Text(if (profileEditMode == "new") "New profile name" else "Rename profile")
                                },
                                singleLine = true,
                                modifier = Modifier.weight(1f),
                            )
                            Button(onClick = {
                                val clean = profileNameInput.trim()
                                if (clean.isEmpty()) {
                                    statusIsError = true
                                    statusMsg = "Profile name cannot be empty"
                                } else {
                                    if (profileEditMode == "new") {
                                        onCreateProfile(clean)
                                        statusIsError = false
                                        statusMsg = "Created profile '$clean'"
                                    } else {
                                        onUpdateProfile(activeIndex, active.copy(name = clean))
                                        statusIsError = false
                                        statusMsg = "Renamed profile to '$clean'"
                                    }
                                    profileEditMode = null
                                }
                            }) { Text("Save") }
                            IconButton(onClick = { profileEditMode = null }) {
                                Icon(Icons.Default.Close, contentDescription = "Cancel")
                            }
                        }
                    }
                }
            }

            item(key = "hardware_card") {
                SectionCard(title = "Hardware & Timing") {
                    Text("Boot Mode", fontSize = 12.sp, color = cs.onSurfaceVariant)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(
                            selected = active.mode == NativeCore.MODE_STAGE1,
                            onClick = { onUpdateProfile(activeIndex, active.copy(mode = NativeCore.MODE_STAGE1)) },
                            label = { Text("Stage 1 (Bare Metal)", fontSize = 12.sp) },
                            colors = chipColors,
                        )
                        FilterChip(
                            selected = active.mode == NativeCore.MODE_STAGE2,
                            onClick = { onUpdateProfile(activeIndex, active.copy(mode = NativeCore.MODE_STAGE2)) },
                            label = { Text("Stage 2 (MOCOR)", fontSize = 12.sp) },
                            colors = chipColors,
                        )
                    }

                    Spacer(Modifier.height(4.dp))
                    Text("Chip Variant", fontSize = 12.sp, color = cs.onSurfaceVariant)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(
                            selected = active.chip == NativeCore.CHIP_SC6531E,
                            onClick = { onUpdateProfile(activeIndex, active.copy(chip = NativeCore.CHIP_SC6531E)) },
                            label = { Text("SC6531E", fontSize = 12.sp) },
                            colors = chipColors,
                        )
                        FilterChip(
                            selected = active.chip == NativeCore.CHIP_SC6531BA,
                            onClick = { onUpdateProfile(activeIndex, active.copy(chip = NativeCore.CHIP_SC6531BA)) },
                            label = { Text("SC6531BA / DA", fontSize = 12.sp) },
                            colors = chipColors,
                        )
                    }

                    Spacer(Modifier.height(2.dp))
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text("Realtime SYST Clock", fontSize = 13.sp, color = cs.onSurface)
                            Text(
                                "Recommended for smooth menus and games",
                                fontSize = 11.sp,
                                color = cs.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = active.realtimeSyst,
                            onCheckedChange = { onUpdateProfile(activeIndex, active.copy(realtimeSyst = it)) },
                        )
                    }
                }
            }

            item(key = "keymap_card") {
                SectionCard(title = "Keymap (Hot-Reload Live)") {
                    ExposedDropdownMenuBox(
                        expanded = keymapDropdownExpanded,
                        onExpandedChange = { keymapDropdownExpanded = it },
                    ) {
                        OutlinedTextField(
                            value = selectedKeymapLabel,
                            onValueChange = {},
                            readOnly = true,
                            singleLine = true,
                            label = { Text("Active keymap") },
                            trailingIcon = {
                                ExposedDropdownMenuDefaults.TrailingIcon(expanded = keymapDropdownExpanded)
                            },
                            colors = ExposedDropdownMenuDefaults.outlinedTextFieldColors(),
                            modifier = Modifier
                                .menuAnchor(MenuAnchorType.PrimaryNotEditable)
                                .fillMaxWidth(),
                        )
                        ExposedDropdownMenu(
                            expanded = keymapDropdownExpanded,
                            onDismissRequest = { keymapDropdownExpanded = false },
                        ) {
                            keymapOptions.forEach { opt ->
                                DropdownMenuItem(
                                    text = {
                                        Text(
                                            text = opt.label,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    },
                                    onClick = {
                                        keymapDropdownExpanded = false
                                        when (opt) {
                                            is KeymapOption.BuiltIn -> {
                                                val err = onApplyKeymapLive(opt.id, active.chip)
                                                if (err == null) {
                                                    onUpdateProfile(
                                                        activeIndex,
                                                        active.copy(keymapSpec = opt.id, customKeymapContent = null),
                                                    )
                                                    statusIsError = false
                                                    statusMsg = "Switched keymap to ${opt.data.name}"
                                                } else {
                                                    statusIsError = true
                                                    statusMsg = "Keymap error: $err"
                                                }
                                            }
                                            is KeymapOption.Custom -> {
                                                scope.launch {
                                                    val text = withContext(Dispatchers.IO) {
                                                        repo.readCustomKeymapText(opt.entry.fileName)
                                                    }
                                                    if (text != null) {
                                                        val err = onApplyKeymapLive(text, active.chip)
                                                        if (err == null) {
                                                            onUpdateProfile(
                                                                activeIndex,
                                                                active.copy(keymapSpec = opt.entry.fileName, customKeymapContent = text),
                                                            )
                                                            statusIsError = false
                                                            statusMsg = "Applied ${opt.entry.displayName} live"
                                                        } else {
                                                            statusIsError = true
                                                            statusMsg = "Keymap error: $err"
                                                        }
                                                    } else {
                                                        statusIsError = true
                                                        statusMsg = "Could not read ${opt.entry.fileName}"
                                                    }
                                                }
                                            }
                                        }
                                    },
                                )
                            }
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        OutlinedButton(
                            onClick = { keymapPicker.launch(arrayOf("*/*")) },
                            modifier = Modifier.weight(1f),
                        ) {
                            Text("Import JSON/TOML", fontSize = 12.sp)
                        }
                        OutlinedButton(
                            onClick = onOpenKeymapTab,
                            modifier = Modifier.weight(1f),
                        ) {
                            Text("Edit Visually", fontSize = 12.sp)
                        }
                    }
                }
            }

            item(key = "storage_card") {
                SectionCard(title = "Storage Files (SAF)") {
                    SafPickerRow(
                        label = "flash.bin",
                        path = active.flashPath,
                        onPick = { flashPicker.launch(arrayOf("*/*")) },
                        onClear = if (active.flashPath != null) {
                            { onUpdateProfile(activeIndex, active.copy(flashPath = null)) }
                        } else null,
                    )
                    HorizontalDivider(color = cs.outlineVariant.copy(alpha = 0.5f))
                    SafPickerRow(
                        label = "sdboot1.bin (optional)",
                        path = active.sdboot1Path,
                        onPick = { sdbootPicker.launch(arrayOf("*/*")) },
                        onClear = if (active.sdboot1Path != null) {
                            { onUpdateProfile(activeIndex, active.copy(sdboot1Path = null)) }
                        } else null,
                    )
                    HorizontalDivider(color = cs.outlineVariant.copy(alpha = 0.5f))
                    SafPickerRow(
                        label = "fpmenu / fpdoom (optional)",
                        path = active.fpmenuPath,
                        onPick = { fpmenuPicker.launch(arrayOf("*/*")) },
                        onClear = if (active.fpmenuPath != null) {
                            { onUpdateProfile(activeIndex, active.copy(fpmenuPath = null)) }
                        } else null,
                    )
                    HorizontalDivider(color = cs.outlineVariant.copy(alpha = 0.5f))
                    SafPickerRow(
                        label = "SD image .img (optional)",
                        path = active.sdImagePath,
                        onPick = { sdPicker.launch(arrayOf("*/*")) },
                        onClear = if (active.sdImagePath != null) {
                            { onUpdateProfile(activeIndex, active.copy(sdImagePath = null)) }
                        } else null,
                    )
                    OutlinedButton(
                        onClick = onOpenSdBuilderTab,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Icon(Icons.Default.SdStorage, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Open SD Image Builder", fontSize = 12.sp)
                    }
                }
            }

            if (statusMsg != null) {
                item(key = "profiles_status") {
                    StatusBanner(text = statusMsg!!, isError = statusIsError)
                }
            }
        }

        // Fixed bottom action bar with Boot / Reboot button.
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(cs.surface)
                .border(0.5.dp, cs.outlineVariant)
                .padding(horizontal = 16.dp, vertical = 12.dp)
                .navigationBarsPadding(),
            horizontalArrangement = Arrangement.End,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Button(
                onClick = onBootActive,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text("Boot / Reboot Active Profile", fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

@Composable
private fun SafPickerRow(
    label: String,
    path: String?,
    onPick: () -> Unit,
    onClear: (() -> Unit)?,
) {
    val cs = MaterialTheme.colorScheme
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(label, fontSize = 13.sp, color = cs.onSurface)
            Text(
                text = path?.let { File(it).name } ?: "Not set",
                fontSize = 11.sp,
                color = if (path != null) cs.primary else cs.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (onClear != null) {
            IconButton(onClick = onClear, modifier = Modifier.size(34.dp)) {
                Icon(
                    Icons.Default.Close,
                    contentDescription = "Clear",
                    tint = cs.onSurfaceVariant,
                    modifier = Modifier.size(18.dp),
                )
            }
        }
        OutlinedButton(onClick = onPick) {
            Text("Choose", fontSize = 12.sp)
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Tab 2: Visual On-Screen Keymap Editor                                      */
/* -------------------------------------------------------------------------- */

private data class EditorButtonDef(
    val title: String,
    val scCode: Int,
    val fixedHwCode: Int? = null,
)

private val EDITOR_BUTTON_ROWS = listOf(
    listOf(EditorButtonDef("MENU", ScCodes.LSOFT), EditorButtonDef("▲", ScCodes.UP), EditorButtonDef("BACK", ScCodes.RSOFT)),
    listOf(EditorButtonDef("◀", ScCodes.LEFT), EditorButtonDef("OK", ScCodes.OK), EditorButtonDef("▶", ScCodes.RIGHT)),
    listOf(EditorButtonDef("CALL", ScCodes.CALL), EditorButtonDef("▼", ScCodes.DOWN), EditorButtonDef("END", -1, fixedHwCode = NativeCore.KEY_POWER)),
    listOf(EditorButtonDef("1", ScCodes.DIGIT_1), EditorButtonDef("2", ScCodes.DIGIT_2), EditorButtonDef("3", ScCodes.DIGIT_3)),
    listOf(EditorButtonDef("4", ScCodes.DIGIT_4), EditorButtonDef("5", ScCodes.DIGIT_5), EditorButtonDef("6", ScCodes.DIGIT_6)),
    listOf(EditorButtonDef("7", ScCodes.DIGIT_7), EditorButtonDef("8", ScCodes.DIGIT_8), EditorButtonDef("9", ScCodes.DIGIT_9)),
    listOf(EditorButtonDef("*", ScCodes.STAR), EditorButtonDef("0", ScCodes.DIGIT_0), EditorButtonDef("#", ScCodes.HASH)),
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun KeymapEditorTabContent(
    active: EmuProfile,
    activeIndex: Int,
    keymapOptions: List<KeymapOption>,
    activeKeymap: KeymapData,
    repo: ProfileRepository,
    onRefreshCustomKeymaps: () -> Unit,
    onApplyKeymapLive: (specOrContent: String, chip: Int) -> String?,
    onUpdateProfile: (Int, EmuProfile) -> Unit,
) {
    val cs = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()

    var draft by remember(activeKeymap) { mutableStateOf(activeKeymap) }
    var selectedOptionKey by remember(keymapOptions, active.keymapSpec, active.customKeymapContent) {
        val matched = keymapOptions.firstOrNull { opt ->
            when (opt) {
                is KeymapOption.BuiltIn -> active.keymapSpec.equals(opt.id, true) && active.customKeymapContent == null
                is KeymapOption.Custom -> active.keymapSpec == opt.entry.fileName
            }
        }?.key ?: keymapOptions.firstOrNull()?.key ?: "builtin:sc6531e"
        mutableStateOf(matched)
    }
    var dropdownExpanded by remember { mutableStateOf(false) }
    var saveName by remember(activeKeymap.name) {
        mutableStateOf(
            activeKeymap.name.lowercase(Locale.ROOT)
                .replace(Regex("[^a-z0-9_-]+"), "_")
                .trim('_')
                .ifBlank { "custom_keymap" }
        )
    }
    var renameMode by remember { mutableStateOf(false) }
    var renameText by remember { mutableStateOf("") }

    var selectedSc by remember { mutableStateOf<Int?>(ScCodes.OK) }
    var editRowText by remember { mutableStateOf((activeKeymap.cellForSc(ScCodes.OK)?.row ?: 0).toString()) }
    var editColText by remember { mutableStateOf((activeKeymap.cellForSc(ScCodes.OK)?.col ?: 0).toString()) }
    var editScHex by remember { mutableStateOf(ScCodes.OK.toString(16).uppercase(Locale.ROOT).padStart(2, '0')) }
    var editLabel by remember { mutableStateOf(activeKeymap.cellForSc(ScCodes.OK)?.label ?: "OK") }
    var editHostKey by remember { mutableStateOf(activeKeymap.cellForSc(ScCodes.OK)?.hostKey ?: "") }
    var statusMsg by remember { mutableStateOf<String?>(null) }
    var statusIsError by remember { mutableStateOf(false) }

    // Memoized derived lookups so typing or selecting keys never rescans the matrix unnecessarily.
    val cellBySc = remember(draft) {
        draft.cells.mapNotNull { c -> c.scCode?.let { it to c } }.toMap()
    }
    val matrixConflicts = remember(draft) { draft.conflictingMatrixSlots() }
    val scConflicts = remember(draft) { draft.conflictingScCodes() }
    val selectedOption = remember(keymapOptions, selectedOptionKey) {
        keymapOptions.firstOrNull { it.key == selectedOptionKey }
    }
    val isCustomSelected = selectedOption is KeymapOption.Custom

    fun loadEditorFor(sc: Int, map: KeymapData) {
        selectedSc = sc
        val cell = map.cellForSc(sc)
        editRowText = (cell?.row ?: 0).toString()
        editColText = (cell?.col ?: 0).toString()
        editScHex = sc.toString(16).uppercase(Locale.ROOT).padStart(2, '0')
        editLabel = cell?.label ?: ""
        editHostKey = cell?.hostKey ?: ""
    }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .navigationBarsPadding(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item(key = "km_selector_card") {
            SectionCard(title = "Keymap Profile (Built-in & Custom)") {
                ExposedDropdownMenuBox(
                    expanded = dropdownExpanded,
                    onExpandedChange = { dropdownExpanded = it },
                ) {
                    OutlinedTextField(
                        value = selectedOption?.label ?: draft.name,
                        onValueChange = {},
                        readOnly = true,
                        singleLine = true,
                        label = { Text("Select preset or custom keymap") },
                        trailingIcon = {
                            ExposedDropdownMenuDefaults.TrailingIcon(expanded = dropdownExpanded)
                        },
                        colors = ExposedDropdownMenuDefaults.outlinedTextFieldColors(),
                        modifier = Modifier
                            .menuAnchor(MenuAnchorType.PrimaryNotEditable)
                            .fillMaxWidth(),
                    )
                    ExposedDropdownMenu(
                        expanded = dropdownExpanded,
                        onDismissRequest = { dropdownExpanded = false },
                    ) {
                        keymapOptions.forEach { opt ->
                            DropdownMenuItem(
                                text = {
                                    Text(
                                        text = opt.label,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                },
                                onClick = {
                                    dropdownExpanded = false
                                    selectedOptionKey = opt.key
                                    renameMode = false
                                    when (opt) {
                                        is KeymapOption.BuiltIn -> {
                                            draft = opt.data
                                            saveName = "${opt.id}_custom"
                                            selectedSc?.let { loadEditorFor(it, opt.data) }
                                            val err = onApplyKeymapLive(opt.id, active.chip)
                                            if (err == null) {
                                                onUpdateProfile(
                                                    activeIndex,
                                                    active.copy(keymapSpec = opt.id, customKeymapContent = null),
                                                )
                                                statusIsError = false
                                                statusMsg = "Switched to built-in '${opt.id}' live"
                                            } else {
                                                statusIsError = true
                                                statusMsg = err
                                            }
                                        }
                                        is KeymapOption.Custom -> {
                                            scope.launch {
                                                val text = withContext(Dispatchers.IO) {
                                                    repo.readCustomKeymapText(opt.entry.fileName)
                                                }
                                                val parsed = text?.let { KeymapData.fromJson(it) }
                                                if (text != null && parsed != null) {
                                                    val err = onApplyKeymapLive(text, active.chip)
                                                    if (err == null) {
                                                        draft = parsed
                                                        saveName = opt.entry.fileName.removeSuffix(".json")
                                                        selectedSc?.let { loadEditorFor(it, parsed) }
                                                        onUpdateProfile(
                                                            activeIndex,
                                                            active.copy(keymapSpec = opt.entry.fileName, customKeymapContent = text),
                                                        )
                                                        statusIsError = false
                                                        statusMsg = "Loaded & applied ${opt.entry.displayName} live"
                                                    } else {
                                                        statusIsError = true
                                                        statusMsg = err
                                                    }
                                                } else {
                                                    statusIsError = true
                                                    statusMsg = "Could not parse ${opt.entry.fileName}"
                                                }
                                            }
                                        }
                                    }
                                },
                            )
                        }
                    }
                }

                // Duplicate (New from current), Rename, Delete (built-in presets protected).
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    OutlinedButton(
                        onClick = {
                            scope.launch {
                                val base = if (selectedOption is KeymapOption.Custom) {
                                    selectedOption.entry.fileName.removeSuffix(".json")
                                } else {
                                    saveName.ifBlank { "custom" }
                                }
                                val (saved, json) = withContext(Dispatchers.IO) {
                                    repo.duplicateCustomKeymap(base, draft)
                                }
                                val err = onApplyKeymapLive(json, active.chip)
                                if (err == null) {
                                    onUpdateProfile(
                                        activeIndex,
                                        active.copy(keymapSpec = saved.name, customKeymapContent = json),
                                    )
                                    saveName = saved.nameWithoutExtension
                                    selectedOptionKey = "custom:${saved.name}"
                                    onRefreshCustomKeymaps()
                                    statusIsError = false
                                    statusMsg = "Created copy ${saved.name} & applied live"
                                } else {
                                    statusIsError = true
                                    statusMsg = err
                                }
                            }
                        },
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Default.ContentCopy, contentDescription = null, modifier = Modifier.size(14.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("New / Copy", fontSize = 11.sp)
                    }
                    OutlinedButton(
                        onClick = {
                            val cur = selectedOption as? KeymapOption.Custom ?: return@OutlinedButton
                            renameMode = true
                            renameText = cur.entry.displayName
                        },
                        enabled = isCustomSelected,
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Default.DriveFileRenameOutline, contentDescription = null, modifier = Modifier.size(15.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("Rename", fontSize = 11.sp)
                    }
                    IconButton(
                        onClick = {
                            val cur = selectedOption as? KeymapOption.Custom ?: return@IconButton
                            scope.launch {
                                val deleted = withContext(Dispatchers.IO) {
                                    repo.deleteCustomKeymap(cur.entry.fileName)
                                }
                                if (deleted) {
                                    onRefreshCustomKeymaps()
                                    if (active.keymapSpec == cur.entry.fileName) {
                                        onApplyKeymapLive("sc6531e", active.chip)
                                        onUpdateProfile(
                                            activeIndex,
                                            active.copy(keymapSpec = "sc6531e", customKeymapContent = null),
                                        )
                                    }
                                    selectedOptionKey = "builtin:sc6531e"
                                    statusIsError = false
                                    statusMsg = "Deleted ${cur.entry.fileName}"
                                }
                            }
                        },
                        enabled = isCustomSelected,
                    ) {
                        Icon(
                            Icons.Default.Delete,
                            contentDescription = "Delete custom keymap",
                            tint = if (isCustomSelected) cs.error else cs.onSurfaceVariant.copy(alpha = 0.4f),
                            modifier = Modifier.size(19.dp),
                        )
                    }
                }

                if (renameMode && selectedOption is KeymapOption.Custom) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        OutlinedTextField(
                            value = renameText,
                            onValueChange = { renameText = it },
                            label = { Text("New keymap name") },
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                        Button(onClick = {
                            val oldName = selectedOption.entry.fileName
                            val targetName = renameText.trim()
                            if (targetName.isEmpty()) {
                                statusIsError = true
                                statusMsg = "Name cannot be empty"
                            } else {
                                scope.launch {
                                    val result = withContext(Dispatchers.IO) {
                                        repo.renameCustomKeymap(oldName, targetName)
                                    }
                                    if (result != null) {
                                        val (newFile, newJson) = result
                                        onUpdateProfile(
                                            activeIndex,
                                            active.copy(keymapSpec = newFile.name, customKeymapContent = newJson),
                                        )
                                        saveName = newFile.nameWithoutExtension
                                        selectedOptionKey = "custom:${newFile.name}"
                                        renameMode = false
                                        onRefreshCustomKeymaps()
                                        statusIsError = false
                                        statusMsg = "Renamed to ${newFile.name}"
                                    } else {
                                        statusIsError = true
                                        statusMsg = "Rename failed"
                                    }
                                }
                            }
                        }) { Text("Save") }
                        IconButton(onClick = { renameMode = false }) {
                            Icon(Icons.Default.Close, contentDescription = "Cancel")
                        }
                    }
                }
            }
        }

        item(key = "km_visual_grid") {
            SectionCard(title = "Tap a Button to Edit (${draft.rows}×${draft.cols})") {
                if (matrixConflicts.isNotEmpty() || scConflicts.isNotEmpty()) {
                    StatusBanner(
                        text = buildString {
                            if (matrixConflicts.isNotEmpty()) {
                                append("Slot conflict at: ")
                                append(matrixConflicts.joinToString { "(${it.first},${it.second})" })
                            }
                            if (scConflicts.isNotEmpty()) {
                                if (isNotEmpty()) append(" · ")
                                append("Duplicate sc_code: ")
                                append(scConflicts.joinToString { "0x${it.toString(16).uppercase(Locale.ROOT)}" })
                            }
                        },
                        isError = true,
                    )
                }

                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    for (rowDefs in EDITOR_BUTTON_ROWS) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            for (def in rowDefs) {
                                val cell = if (def.fixedHwCode == null) cellBySc[def.scCode] else null
                                val isConflict = cell != null && (
                                    (cell.row to cell.col) in matrixConflicts ||
                                        (cell.scCode != null && cell.scCode in scConflicts)
                                    )
                                val isSelected = def.fixedHwCode == null && selectedSc == def.scCode
                                val subtitle = when {
                                    def.fixedHwCode != null -> "PWR 0xFE"
                                    cell != null -> "(${cell.row},${cell.col}) 0x${cell.hwCode.toString(16).uppercase(Locale.ROOT).padStart(2, '0')}"
                                    else -> "Unmapped"
                                }
                                val bg = when {
                                    isConflict -> cs.errorContainer
                                    isSelected -> cs.primaryContainer
                                    def.fixedHwCode != null -> cs.surfaceContainerLow
                                    else -> cs.surfaceVariant
                                }
                                val border = when {
                                    isConflict -> cs.error
                                    isSelected -> cs.primary
                                    else -> cs.outlineVariant
                                }
                                val btnShape = RoundedCornerShape(10.dp)
                                Box(
                                    modifier = Modifier
                                        .weight(1f)
                                        .height(46.dp)
                                        .background(bg, btnShape)
                                        .border(if (isSelected || isConflict) 1.5.dp else 1.dp, border, btnShape)
                                        .clickable(enabled = def.fixedHwCode == null) {
                                            loadEditorFor(def.scCode, draft)
                                        },
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                                        Text(
                                            text = def.title,
                                            color = if (isConflict) cs.onErrorContainer else if (isSelected) cs.onPrimaryContainer else cs.onSurface,
                                            fontSize = 13.sp,
                                            fontWeight = FontWeight.SemiBold,
                                        )
                                        Text(
                                            text = subtitle,
                                            color = if (isConflict) cs.onErrorContainer else cs.onSurfaceVariant,
                                            fontSize = 9.sp,
                                            fontFamily = FontFamily.Monospace,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        val curSc = selectedSc
        if (curSc != null) {
            item(key = "km_cell_editor") {
                SectionCard(title = "Edit Mapping · sc_code 0x${curSc.toString(16).uppercase(Locale.ROOT).padStart(2, '0')}") {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        OutlinedTextField(
                            value = editRowText,
                            onValueChange = { editRowText = it.filter(Char::isDigit).take(1) },
                            label = { Text("Row (0–7)") },
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            modifier = Modifier.weight(1f),
                        )
                        OutlinedTextField(
                            value = editColText,
                            onValueChange = { editColText = it.filter(Char::isDigit).take(1) },
                            label = { Text("Col (0–7)") },
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            modifier = Modifier.weight(1f),
                        )
                        OutlinedTextField(
                            value = editScHex,
                            onValueChange = { editScHex = it.take(4) },
                            label = { Text("Hex SC") },
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        OutlinedTextField(
                            value = editLabel,
                            onValueChange = { editLabel = it.take(12) },
                            label = { Text("Label") },
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                        OutlinedTextField(
                            value = editHostKey,
                            onValueChange = { editHostKey = it.take(16) },
                            label = { Text("Host key (opt)") },
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Button(
                            onClick = {
                                val r = editRowText.toIntOrNull()?.takeIf { it in 0..7 }
                                val c = editColText.toIntOrNull()?.takeIf { it in 0..7 }
                                val sc = parseHexByte(editScHex)
                                if (r == null || c == null || sc == null) {
                                    statusIsError = true
                                    statusMsg = "Enter row 0–7, col 0–7, and hex sc_code (00–FF)"
                                } else {
                                    draft = draft.withButtonUpdated(
                                        oldScCode = curSc,
                                        newRow = r,
                                        newCol = c,
                                        newScCode = sc,
                                        newLabel = editLabel,
                                        newHostKey = editHostKey,
                                        allowConflictAtTarget = true,
                                    )
                                    selectedSc = sc
                                    val hwByte = ((c and 0x07) shl 4) or (r and 0x07)
                                    statusIsError = false
                                    statusMsg = "Mapped '${editLabel.ifBlank { "key" }}' → ($r,$c) hw=0x${hwByte.toString(16).uppercase(Locale.ROOT).padStart(2, '0')}"
                                }
                            },
                            modifier = Modifier.weight(1f),
                        ) {
                            Text("Update Key")
                        }
                        OutlinedButton(
                            onClick = {
                                draft = draft.withButtonUpdated(
                                    oldScCode = curSc,
                                    newRow = 0,
                                    newCol = 0,
                                    newScCode = null,
                                    newLabel = "",
                                    newHostKey = null,
                                )
                                statusIsError = false
                                statusMsg = "Unmapped 0x${curSc.toString(16).uppercase(Locale.ROOT).padStart(2, '0')}"
                            },
                        ) {
                            Text("Unmap")
                        }
                    }
                }
            }
        }

        item(key = "km_save_card") {
            SectionCard(title = "Save & Apply Live") {
                OutlinedTextField(
                    value = saveName,
                    onValueChange = { saveName = it },
                    label = { Text("Custom keymap name") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Button(
                    onClick = {
                        val cleanName = saveName.trim().ifBlank { "custom_keymap" }
                        val named = draft.copy(name = cleanName)
                        val json = named.toJsonString()
                        val err = onApplyKeymapLive(json, active.chip)
                        if (err == null) {
                            scope.launch {
                                val saved = withContext(Dispatchers.IO) {
                                    repo.saveCustomKeymap(cleanName, json)
                                }
                                onUpdateProfile(
                                    activeIndex,
                                    active.copy(keymapSpec = saved.name, customKeymapContent = json),
                                )
                                onRefreshCustomKeymaps()
                                selectedOptionKey = "custom:${saved.name}"
                                draft = named
                                statusIsError = false
                                statusMsg = "Saved ${saved.name} & applied live"
                            }
                        } else {
                            statusIsError = true
                            statusMsg = "Apply failed: $err"
                        }
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Default.Save, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("Save to Keymaps & Apply Live")
                }
            }
        }

        if (statusMsg != null) {
            item(key = "km_status") {
                StatusBanner(text = statusMsg!!, isError = statusIsError)
            }
        }
    }
}

private fun parseHexByte(raw: String): Int? {
    val clean = raw.trim().removePrefix("0x").removePrefix("0X")
    if (clean.isEmpty()) return null
    val value = clean.toIntOrNull(16) ?: return null
    return if (value in 0..0xFF) value else null
}

/* -------------------------------------------------------------------------- */
/* Tab 3: Pure-Kotlin MBR + FAT32 SD Image Builder                            */
/* -------------------------------------------------------------------------- */

@Composable
private fun SdBuilderTabContent(
    active: EmuProfile,
    activeIndex: Int,
    sdImages: List<SdImageEntry>,
    repo: ProfileRepository,
    onRefreshImages: () -> Unit,
    onUpdateProfile: (Int, EmuProfile) -> Unit,
) {
    val cs = MaterialTheme.colorScheme
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    var imageName by remember { mutableStateOf("fpdoom_sd") }
    var volumeLabel by remember { mutableStateOf("SC6531SD") }
    var selectedPresetMiB by remember { mutableIntStateOf(64) }
    var useCustomSize by remember { mutableStateOf(false) }
    var customSizeText by remember { mutableStateOf("64") }

    var staged by remember { mutableStateOf<List<StagedEntry>>(emptyList()) }
    var currentDirId by remember { mutableStateOf<String?>(null) }
    var showNewFolderRow by remember { mutableStateOf(false) }
    var newFolderName by remember { mutableStateOf("") }
    var renamingEntry by remember { mutableStateOf<StagedEntry?>(null) }
    var renameText by remember { mutableStateOf("") }

    var isBuilding by remember { mutableStateOf(false) }
    var progressStage by remember { mutableStateOf("") }
    var progressFrac by remember { mutableStateOf(0f) }
    var statusMsg by remember { mutableStateOf<String?>(null) }
    var statusIsError by remember { mutableStateOf(false) }
    var exportSourceFile by remember { mutableStateOf<File?>(null) }
    var extractSourceUri by remember { mutableStateOf<Uri?>(null) }
    var extractSourceName by remember { mutableStateOf<String?>(null) }

    val openImgLauncher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            isBuilding = true
            progressFrac = 0.05f
            progressStage = "Opening existing .img…"
            statusMsg = null
            scope.launch {
                runCatching {
                    withContext(Dispatchers.IO) {
                        val srcName = repo.resolveDisplayName(uri) ?: "sd.img"
                        val srcTmp = File(context.cacheDir, "sd_open_src.img")
                        val extractDir = File(context.cacheDir, "sd_unpack")
                        try {
                            context.contentResolver.openInputStream(uri)?.use { input ->
                                srcTmp.outputStream().use { output -> input.copyTo(output, bufferSize = 32 * 1024) }
                            } ?: error("Cannot open selected .img")
                            val unpacked = Fat32Builder.unpackImage(srcTmp, extractDir) { stage, frac ->
                                scope.launch(Dispatchers.Main) {
                                    progressStage = stage
                                    progressFrac = frac
                                }
                            }
                            srcName to unpacked
                        } finally {
                            srcTmp.delete()
                        }
                    }
                }.onSuccess { (srcName, unpacked) ->
                    isBuilding = false
                    staged = unpacked.entries
                    currentDirId = null
                    imageName = srcName.removeSuffix(".img").removeSuffix(".IMG").ifBlank { "fpdoom_sd" }
                    volumeLabel = unpacked.volumeLabel
                    if (unpacked.sizeMiB in listOf(32, 64, 128)) {
                        useCustomSize = false
                        selectedPresetMiB = unpacked.sizeMiB
                    } else {
                        useCustomSize = true
                    }
                    customSizeText = unpacked.sizeMiB.toString()
                    val fileCount = unpacked.entries.count { !it.isDirectory }
                    val kind = if (unpacked.isMbr) "MBR FAT32" else "Superfloppy FAT32"
                    statusIsError = false
                    statusMsg = "Opened $srcName ($kind, ${unpacked.sizeMiB} MiB, $fileCount files)"
                }.onFailure {
                    isBuilding = false
                    statusIsError = true
                    statusMsg = "Open .img failed: ${it.message}"
                }
            }
        }
    }

    val extractEntryLauncher = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { destUri ->
        val srcUri = extractSourceUri
        val srcName = extractSourceName ?: "file.bin"
        extractSourceUri = null
        extractSourceName = null
        if (destUri != null && srcUri != null) {
            scope.launch {
                runCatching {
                    withContext(Dispatchers.IO) {
                        context.contentResolver.openInputStream(srcUri)?.use { input ->
                            context.contentResolver.openOutputStream(destUri)?.use { output ->
                                input.copyTo(output, bufferSize = 32 * 1024)
                            } ?: error("Cannot open destination")
                        } ?: error("Cannot read staged file")
                    }
                }.onSuccess {
                    statusIsError = false
                    statusMsg = "Extracted $srcName"
                }.onFailure {
                    statusIsError = true
                    statusMsg = "Extract failed: ${it.message}"
                }
            }
        }
    }

    val addFilesLauncher = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) {
            val targetParent = currentDirId
            val existingSnapshot = staged
            scope.launch {
                val added = withContext(Dispatchers.IO) {
                    val existingNames = existingSnapshot.filter { it.parentId == targetParent }
                        .map { it.name.lowercase(Locale.ROOT) }.toMutableSet()
                    uris.mapIndexed { idx, uri ->
                        val baseName = (repo.resolveDisplayName(uri) ?: "file_$idx.bin")
                            .replace(Regex("[\\\\/:*?\"<>|]"), "_")
                        val unique = ensureUniqueName(baseName, existingNames)
                        existingNames.add(unique.lowercase(Locale.ROOT))
                        StagedEntry(
                            name = unique,
                            isDirectory = false,
                            parentId = targetParent,
                            sourceUri = uri,
                            sizeBytes = repo.resolveFileSize(uri),
                        )
                    }
                }
                staged = staged + added
                statusIsError = false
                statusMsg = "Staged ${added.size} file(s)"
            }
        }
    }

    val addFolderLauncher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { treeUri ->
        if (treeUri != null) {
            val targetParent = currentDirId
            val existingSnapshot = staged
            scope.launch {
                runCatching {
                    withContext(Dispatchers.IO) {
                        Fat32Builder.importDocumentTree(context, treeUri, targetParent, existingSnapshot)
                    }
                }.onSuccess { imported ->
                    staged = staged + imported
                    val filesCount = imported.count { !it.isDirectory }
                    statusIsError = false
                    statusMsg = "Imported folder tree ($filesCount files)"
                }.onFailure {
                    statusIsError = true
                    statusMsg = "Folder import failed: ${it.message}"
                }
            }
        }
    }

    val exportLauncher = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { destUri ->
        val src = exportSourceFile
        exportSourceFile = null
        if (destUri != null && src != null && src.isFile) {
            scope.launch {
                runCatching {
                    withContext(Dispatchers.IO) { repo.exportFileToSaf(src, destUri) }
                }.onSuccess {
                    statusIsError = false
                    statusMsg = "Exported ${src.name}"
                }.onFailure {
                    statusIsError = true
                    statusMsg = "Export failed: ${it.message}"
                }
            }
        }
    }

    val byId = remember(staged) { staged.associateBy { it.id } }
    val breadcrumb = remember(currentDirId, byId) {
        val parts = mutableListOf<StagedEntry>()
        var cursor = currentDirId?.let { byId[it] }
        while (cursor != null) {
            parts.add(0, cursor)
            cursor = cursor.parentId?.let { byId[it] }
        }
        parts
    }
    val visibleEntries = remember(staged, currentDirId) {
        staged.filter { it.parentId == currentDirId }
            .sortedWith(compareBy({ !it.isDirectory }, { it.name.lowercase(Locale.ROOT) }))
    }
    val stagedTotalBytes = remember(staged) { staged.filter { !it.isDirectory }.sumOf { it.sizeBytes } }
    val stagedFileCount = remember(staged) { staged.count { !it.isDirectory } }

    val chipColors = FilterChipDefaults.filterChipColors(
        containerColor = cs.surfaceVariant,
        selectedContainerColor = cs.primaryContainer,
        labelColor = cs.onSurfaceVariant,
        selectedLabelColor = cs.onPrimaryContainer,
    )

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .navigationBarsPadding(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item(key = "sd_settings") {
            SectionCard(title = "Image Settings (MBR + FAT32)") {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OutlinedTextField(
                        value = imageName,
                        onValueChange = { imageName = it },
                        label = { Text("Image name") },
                        singleLine = true,
                        modifier = Modifier.weight(1.2f),
                    )
                    OutlinedTextField(
                        value = volumeLabel,
                        onValueChange = { volumeLabel = it.take(11) },
                        label = { Text("Volume") },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                }

                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    for (preset in listOf(32, 64, 128)) {
                        FilterChip(
                            selected = !useCustomSize && selectedPresetMiB == preset,
                            onClick = {
                                useCustomSize = false
                                selectedPresetMiB = preset
                                customSizeText = preset.toString()
                            },
                            label = { Text("$preset MB", fontSize = 12.sp) },
                            colors = chipColors,
                        )
                    }
                    FilterChip(
                        selected = useCustomSize,
                        onClick = { useCustomSize = true },
                        label = { Text("Custom", fontSize = 12.sp) },
                        colors = chipColors,
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OutlinedButton(
                        onClick = {
                            staged = emptyList()
                            currentDirId = null
                            File(context.cacheDir, "sd_unpack").deleteRecursively()
                            statusIsError = false
                            statusMsg = "Started new empty image"
                        },
                        enabled = !isBuilding,
                        modifier = Modifier.weight(1f),
                    ) {
                        Text("New Image", fontSize = 12.sp)
                    }
                    OutlinedButton(
                        onClick = { openImgLauncher.launch(arrayOf("*/*")) },
                        enabled = !isBuilding,
                        modifier = Modifier.weight(1.25f),
                    ) {
                        Icon(Icons.Default.FolderOpen, contentDescription = null, modifier = Modifier.size(15.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("Open Existing .img…", fontSize = 12.sp, maxLines = 1)
                    }
                }

                if (useCustomSize) {
                    OutlinedTextField(
                        value = customSizeText,
                        onValueChange = { customSizeText = it.filter(Char::isDigit).take(4) },
                        label = { Text("Custom size (32–2048 MB)") },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }

                val resolvedSizeMiB = if (useCustomSize) (customSizeText.toIntOrNull() ?: 64) else selectedPresetMiB
                Text(
                    text = "Target: ${resolvedSizeMiB.coerceIn(32, 2048)} MiB · Staged: ${formatBytes(stagedTotalBytes)} ($stagedFileCount files)",
                    fontSize = 11.sp,
                    color = cs.onSurfaceVariant,
                )
            }
        }

        item(key = "sd_controls") {
            SectionCard(title = "Staged Contents") {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    if (currentDirId != null) {
                        IconButton(
                            onClick = { currentDirId = byId[currentDirId]?.parentId },
                            modifier = Modifier.size(30.dp),
                        ) {
                            Icon(
                                Icons.AutoMirrored.Filled.ArrowBack,
                                contentDescription = "Up",
                                modifier = Modifier.size(16.dp),
                            )
                        }
                    }
                    Text(
                        text = "/",
                        color = cs.primary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.clickable { currentDirId = null }.padding(horizontal = 4.dp),
                    )
                    breadcrumb.forEach { dir ->
                        Text("/", color = cs.onSurfaceVariant, fontSize = 12.sp)
                        Text(
                            text = dir.name,
                            color = cs.primary,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Medium,
                            modifier = Modifier.clickable { currentDirId = dir.id }.padding(horizontal = 4.dp),
                        )
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    OutlinedButton(
                        onClick = { addFilesLauncher.launch(arrayOf("*/*")) },
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Default.Add, contentDescription = null, modifier = Modifier.size(15.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("Files", fontSize = 11.sp)
                    }
                    OutlinedButton(
                        onClick = { addFolderLauncher.launch(null) },
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Default.FolderOpen, contentDescription = null, modifier = Modifier.size(15.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("Folder", fontSize = 11.sp)
                    }
                    OutlinedButton(
                        onClick = {
                            showNewFolderRow = !showNewFolderRow
                            newFolderName = ""
                        },
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Default.CreateNewFolder, contentDescription = null, modifier = Modifier.size(15.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("Mkdir", fontSize = 11.sp)
                    }
                }

                if (showNewFolderRow) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        OutlinedTextField(
                            value = newFolderName,
                            onValueChange = { newFolderName = it },
                            label = { Text("New folder name") },
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                        Button(onClick = {
                            val err = Fat32Builder.validateEntryName(newFolderName)
                            if (err != null) {
                                statusIsError = true
                                statusMsg = err
                            } else {
                                val name = newFolderName.trim()
                                val clash = staged.any {
                                    it.parentId == currentDirId && it.name.equals(name, ignoreCase = true)
                                }
                                if (clash) {
                                    statusIsError = true
                                    statusMsg = "An entry named '$name' already exists here"
                                } else {
                                    staged = staged + StagedEntry(
                                        name = name,
                                        isDirectory = true,
                                        parentId = currentDirId,
                                    )
                                    showNewFolderRow = false
                                    newFolderName = ""
                                    statusIsError = false
                                    statusMsg = "Created folder '$name'"
                                }
                            }
                        }) { Text("Add") }
                    }
                }

                renamingEntry?.let { target ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        OutlinedTextField(
                            value = renameText,
                            onValueChange = { renameText = it },
                            label = { Text("Rename '${target.name}'") },
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                        Button(onClick = {
                            val err = Fat32Builder.validateEntryName(renameText)
                            if (err != null) {
                                statusIsError = true
                                statusMsg = err
                            } else {
                                val newName = renameText.trim()
                                val clash = staged.any {
                                    it.id != target.id && it.parentId == target.parentId && it.name.equals(newName, ignoreCase = true)
                                }
                                if (clash) {
                                    statusIsError = true
                                    statusMsg = "Name '$newName' already exists in this folder"
                                } else {
                                    staged = staged.map { if (it.id == target.id) it.copy(name = newName) else it }
                                    renamingEntry = null
                                    statusIsError = false
                                    statusMsg = "Renamed to '$newName'"
                                }
                            }
                        }) { Text("Save") }
                        IconButton(onClick = { renamingEntry = null }) {
                            Icon(Icons.Default.Close, contentDescription = "Cancel")
                        }
                    }
                }

                if (visibleEntries.isEmpty()) {
                    Text(
                        text = "Folder is empty. Add files, import a folder, or create a subfolder.",
                        fontSize = 12.sp,
                        color = cs.onSurfaceVariant,
                        modifier = Modifier.padding(vertical = 4.dp),
                    )
                }
            }
        }

        items(visibleEntries, key = { "staged:${it.id}" }) { entry ->
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(cs.surfaceContainer, MenuRowShape)
                    .clickable(enabled = entry.isDirectory) { currentDirId = entry.id }
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    imageVector = if (entry.isDirectory) Icons.Default.Folder else Icons.AutoMirrored.Filled.InsertDriveFile,
                    contentDescription = null,
                    tint = if (entry.isDirectory) cs.primary else cs.onSurfaceVariant,
                    modifier = Modifier.size(18.dp),
                )
                Column(Modifier.weight(1f)) {
                    Text(
                        text = entry.name,
                        fontSize = 12.sp,
                        color = cs.onSurface,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = if (entry.isDirectory) "Folder" else formatBytes(entry.sizeBytes),
                        fontSize = 10.sp,
                        color = cs.onSurfaceVariant,
                    )
                }
                if (!entry.isDirectory && entry.sourceUri != null) {
                    IconButton(
                        onClick = {
                            extractSourceUri = entry.sourceUri
                            extractSourceName = entry.name
                            extractEntryLauncher.launch(entry.name)
                        },
                        modifier = Modifier.size(30.dp),
                    ) {
                        Icon(Icons.Default.Upload, contentDescription = "Extract / Save File", modifier = Modifier.size(16.dp))
                    }
                }
                IconButton(
                    onClick = {
                        renamingEntry = entry
                        renameText = entry.name
                    },
                    modifier = Modifier.size(30.dp),
                ) {
                    Icon(Icons.Default.DriveFileRenameOutline, contentDescription = "Rename", modifier = Modifier.size(16.dp))
                }
                IconButton(
                    onClick = {
                        staged = removeEntryRecursive(staged, entry.id)
                        if (currentDirId == entry.id) currentDirId = entry.parentId
                    },
                    modifier = Modifier.size(30.dp),
                ) {
                    Icon(Icons.Default.Delete, contentDescription = "Delete", tint = cs.error, modifier = Modifier.size(16.dp))
                }
            }
        }

        item(key = "sd_build_btn") {
            Button(
                onClick = {
                    val rawSize = if (useCustomSize) (customSizeText.toIntOrNull() ?: 0) else selectedPresetMiB
                    if (rawSize !in 32..2048) {
                        statusIsError = true
                        statusMsg = "Image size must be between 32 and 2048 MB"
                        return@Button
                    }
                    val safeBase = imageName.trim()
                        .replace(Regex("[^a-zA-Z0-9._-]"), "_")
                        .trim('_', '.')
                        .ifBlank { "sd_image" }
                    val fileName = if (safeBase.endsWith(".img", true)) safeBase else "$safeBase.img"
                    val outFile = File(repo.sdImagesDir, fileName)
                    val entriesSnapshot = staged

                    isBuilding = true
                    progressFrac = 0f
                    progressStage = "Starting…"
                    statusMsg = null
                    scope.launch {
                        runCatching {
                            withContext(Dispatchers.IO) {
                                Fat32Builder.buildImage(
                                    context = context,
                                    outFile = outFile,
                                    sizeMiB = rawSize,
                                    volumeLabel = volumeLabel,
                                    entries = entriesSnapshot,
                                    onProgress = { stage, frac ->
                                        scope.launch(Dispatchers.Main) {
                                            progressStage = stage
                                            progressFrac = frac
                                        }
                                    },
                                )
                            }
                        }.onSuccess {
                            onRefreshImages()
                            isBuilding = false
                            statusIsError = false
                            statusMsg = "Built ${outFile.name} (${formatBytes(outFile.length())})"
                        }.onFailure {
                            isBuilding = false
                            statusIsError = true
                            statusMsg = "Build failed: ${it.message}"
                        }
                    }
                },
                enabled = !isBuilding,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Icon(Icons.Default.SdStorage, contentDescription = null, modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(6.dp))
                Text(if (isBuilding) "Generating…" else "Generate MBR + FAT32 Image")
            }
        }

        if (isBuilding) {
            item(key = "sd_progress") {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    LinearProgressIndicator(
                        progress = { progressFrac },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Text(progressStage, fontSize = 11.sp, color = cs.onSurfaceVariant)
                }
            }
        }

        if (statusMsg != null) {
            item(key = "sd_status") {
                StatusBanner(text = statusMsg!!, isError = statusIsError)
            }
        }

        if (sdImages.isNotEmpty()) {
            item(key = "sd_saved_header") {
                Text(
                    text = "Generated SD Images (${sdImages.size})",
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = cs.primary,
                    modifier = Modifier.padding(top = 4.dp),
                )
            }
            items(sdImages, key = { "img:${it.path}" }) { img ->
                val isAttached = active.sdImagePath == img.path
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(if (isAttached) cs.primaryContainer else cs.surfaceContainer, MenuRowShape)
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(
                            text = img.fileName,
                            fontSize = 12.sp,
                            color = cs.onSurface,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = buildString {
                                append(formatBytes(img.sizeBytes))
                                if (isAttached) append(" · Attached")
                            },
                            fontSize = 10.sp,
                            color = if (isAttached) cs.primary else cs.onSurfaceVariant,
                        )
                    }
                    IconButton(
                        onClick = {
                            onUpdateProfile(activeIndex, active.copy(sdImagePath = img.path))
                            statusIsError = false
                            statusMsg = "Attached ${img.fileName} to '${active.name}'"
                        },
                        modifier = Modifier.size(34.dp),
                    ) {
                        Icon(Icons.Default.AttachFile, contentDescription = "Attach to Profile", tint = cs.primary, modifier = Modifier.size(18.dp))
                    }
                    IconButton(
                        onClick = {
                            exportSourceFile = File(img.path)
                            exportLauncher.launch(img.fileName)
                        },
                        modifier = Modifier.size(34.dp),
                    ) {
                        Icon(Icons.Default.Upload, contentDescription = "Export", modifier = Modifier.size(18.dp))
                    }
                    IconButton(
                        onClick = {
                            scope.launch {
                                val deleted = withContext(Dispatchers.IO) { repo.deleteSdImage(img.fileName) }
                                if (deleted) {
                                    if (isAttached) {
                                        onUpdateProfile(activeIndex, active.copy(sdImagePath = null))
                                    }
                                    onRefreshImages()
                                    statusIsError = false
                                    statusMsg = "Deleted ${img.fileName}"
                                }
                            }
                        },
                        modifier = Modifier.size(34.dp),
                    ) {
                        Icon(Icons.Default.Delete, contentDescription = "Delete", tint = cs.error, modifier = Modifier.size(18.dp))
                    }
                }
            }
        }
    }
}

private fun removeEntryRecursive(entries: List<StagedEntry>, rootId: String): List<StagedEntry> {
    val toRemove = mutableSetOf(rootId)
    var changed = true
    while (changed) {
        changed = false
        for (e in entries) {
            if (e.parentId in toRemove && toRemove.add(e.id)) {
                changed = true
            }
        }
    }
    return entries.filterNot { it.id in toRemove }
}

private fun ensureUniqueName(desired: String, usedLower: Set<String>): String {
    if (desired.lowercase(Locale.ROOT) !in usedLower) return desired
    val dot = desired.lastIndexOf('.')
    val base = if (dot > 0) desired.substring(0, dot) else desired
    val ext = if (dot > 0) desired.substring(dot) else ""
    var i = 1
    while (true) {
        val cand = "${base}_$i$ext"
        if (cand.lowercase(Locale.ROOT) !in usedLower) return cand
        i++
    }
}

private fun formatBytes(bytes: Long): String = when {
    bytes >= 1024L * 1024L * 1024L -> "${"%.2f".format(bytes / (1024.0 * 1024.0 * 1024.0))} GiB"
    bytes >= 1024L * 1024L -> "${"%.1f".format(bytes / (1024.0 * 1024.0))} MiB"
    bytes >= 1024L -> "${"%.1f".format(bytes / 1024.0)} KiB"
    else -> "$bytes B"
}

/* -------------------------------------------------------------------------- */
/* Shared Menu UI Helpers                                                     */
/* -------------------------------------------------------------------------- */

private val MenuCardShape = RoundedCornerShape(14.dp)
private val MenuRowShape = RoundedCornerShape(10.dp)

@Composable
private fun SectionCard(
    title: String,
    content: @Composable () -> Unit,
) {
    val cs = MaterialTheme.colorScheme
    // Single flat fill pass (no nested Surface/Card shadowElevation or extra inner border overdraw).
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(cs.surfaceContainer, MenuCardShape)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            text = title,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            color = cs.primary,
            letterSpacing = 0.4.sp,
        )
        content()
    }
}

@Composable
private fun StatusBanner(text: String, isError: Boolean) {
    val cs = MaterialTheme.colorScheme
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .background(if (isError) cs.errorContainer else cs.primaryContainer, MenuRowShape)
            .padding(horizontal = 12.dp, vertical = 8.dp),
    ) {
        Text(
            text = text,
            color = if (isError) cs.onErrorContainer else cs.onPrimaryContainer,
            fontSize = 12.sp,
        )
    }
}
