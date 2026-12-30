package com.sc6531emu

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import androidx.compose.runtime.Immutable
import java.io.File
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Calendar
import java.util.Locale
import java.util.UUID

/**
 * Pure-Kotlin staged entry for the in-app MBR + FAT32 SD Image Builder.
 */
@Immutable
data class StagedEntry(
    val id: String = UUID.randomUUID().toString(),
    val name: String,
    val isDirectory: Boolean,
    val parentId: String? = null, // null == root "/"
    val sourceUri: Uri? = null,
    val sizeBytes: Long = 0L,
)

/**
 * Zero-dependency pure-Kotlin MBR + FAT32 (VFAT LFN + 8.3) disk image generator.
 * Streams file contents directly into a [RandomAccessFile] so images up to 2048 MiB
 * build safely without loading payloads into RAM.
 */
object Fat32Builder {
    private const val SECTOR_SIZE = 512
    private const val PART_LBA_START = 2048L
    private const val RESERVED_SECTORS = 32
    private const val NUM_FATS = 2
    private const val ROOT_CLUSTER = 2
    private const val ATTR_LFN = 0x0F
    private const val ATTR_DIRECTORY = 0x10
    private const val ATTR_ARCHIVE = 0x20
    private const val EOC = 0x0FFFFFFF

    data class Geometry(
        val totalSectors: Long,
        val partSectors: Long,
        val sectorsPerCluster: Int,
        val fatSectors: Long,
        val clusterCount: Long,
    ) {
        val clusterBytes: Int get() = sectorsPerCluster * SECTOR_SIZE
        val fat1Lba: Long get() = PART_LBA_START + RESERVED_SECTORS
        val dataStartLba: Long get() = fat1Lba + fatSectors * NUM_FATS
    }

    fun computeGeometry(sizeMiB: Int): Geometry {
        val clampedMiB = sizeMiB.coerceIn(32, 2048)
        val totalSectors = clampedMiB.toLong() * 2048L
        val partSectors = totalSectors - PART_LBA_START

        fun solveForSpc(spc: Int): Geometry {
            var fatSectors = 128L
            repeat(12) {
                val dataSectors = (partSectors - RESERVED_SECTORS - fatSectors * NUM_FATS).coerceAtLeast(0L)
                val clusters = dataSectors / spc
                val neededFat = ((clusters + 2L) * 4L + SECTOR_SIZE - 1L) / SECTOR_SIZE
                if (neededFat == fatSectors) {
                    return Geometry(totalSectors, partSectors, spc, fatSectors, clusters)
                }
                fatSectors = neededFat
            }
            val dataSectors = (partSectors - RESERVED_SECTORS - fatSectors * NUM_FATS).coerceAtLeast(0L)
            return Geometry(totalSectors, partSectors, spc, fatSectors, dataSectors / spc)
        }

        // Choose the largest cluster size that still satisfies the FAT32 65,525-cluster threshold.
        for (spc in intArrayOf(8, 4, 2, 1)) {
            val g = solveForSpc(spc)
            if (g.clusterCount >= 65_525L) return g
        }
        return solveForSpc(1)
    }

    /**
     * Validate a single FAT32 entry filename/folder name.
     */
    fun validateEntryName(raw: String): String? {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) return "Name cannot be empty"
        if (trimmed == "." || trimmed == "..") return "Reserved name"
        if (trimmed.length > 200) return "Name is too long"
        if (trimmed.any { it in "\\/:*?\"<>|" || it.code < 0x20 }) {
            return "Contains invalid FAT32 characters"
        }
        if (trimmed.endsWith('.')) return "Name cannot end with '.'"
        return null
    }

    /**
     * Import a SAF document tree recursively into staged entries using [DocumentsContract]
     * (zero extra AndroidX DocumentFile dependency).
     */
    fun importDocumentTree(
        context: Context,
        treeUri: Uri,
        parentId: String?,
        existing: List<StagedEntry>,
    ): List<StagedEntry> {
        val resolver = context.contentResolver
        val added = mutableListOf<StagedEntry>()
        val usedNamesByParent = mutableMapOf<String?, MutableSet<String>>()
        for (e in existing) {
            usedNamesByParent.getOrPut(e.parentId) { mutableSetOf() }.add(e.name.lowercase(Locale.ROOT))
        }

        fun uniqueName(pId: String?, desired: String): String {
            val clean = desired.trim().replace(Regex("[\\\\/:*?\"<>|]"), "_").trimEnd('.').ifBlank { "item" }
            val set = usedNamesByParent.getOrPut(pId) { mutableSetOf() }
            if (set.add(clean.lowercase(Locale.ROOT))) return clean
            val dot = clean.lastIndexOf('.')
            val base = if (dot > 0) clean.substring(0, dot) else clean
            val ext = if (dot > 0) clean.substring(dot) else ""
            var i = 1
            while (true) {
                val cand = "${base}_$i$ext"
                if (set.add(cand.lowercase(Locale.ROOT))) return cand
                i++
            }
        }

        fun walk(documentId: String, currentParentId: String?) {
            val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, documentId)
            val projection = arrayOf(
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE,
                DocumentsContract.Document.COLUMN_SIZE,
            )
            resolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
                while (cursor.moveToNext()) {
                    val childDocId = cursor.getString(0) ?: continue
                    val rawName = cursor.getString(1) ?: "item"
                    val mime = cursor.getString(2) ?: ""
                    val size = if (cursor.isNull(3)) 0L else cursor.getLong(3)
                    val isDir = mime == DocumentsContract.Document.MIME_TYPE_DIR
                    val entryName = uniqueName(currentParentId, rawName)
                    if (isDir) {
                        val dirEntry = StagedEntry(
                            name = entryName,
                            isDirectory = true,
                            parentId = currentParentId,
                        )
                        added.add(dirEntry)
                        walk(childDocId, dirEntry.id)
                    } else {
                        val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, childDocId)
                        added.add(
                            StagedEntry(
                                name = entryName,
                                isDirectory = false,
                                parentId = currentParentId,
                                sourceUri = docUri,
                                sizeBytes = size.coerceAtLeast(0L),
                            )
                        )
                    }
                }
            }
        }

        val rootDocId = DocumentsContract.getTreeDocumentId(treeUri)
        val rootName = queryTreeName(context, treeUri, rootDocId) ?: "folder"
        val folderEntry = StagedEntry(
            name = uniqueName(parentId, rootName),
            isDirectory = true,
            parentId = parentId,
        )
        added.add(folderEntry)
        walk(rootDocId, folderEntry.id)
        return added
    }

    private fun queryTreeName(context: Context, treeUri: Uri, docId: String): String? = runCatching {
        val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
        context.contentResolver.query(
            docUri,
            arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME),
            null,
            null,
            null,
        )?.use { cursor ->
            if (cursor.moveToFirst()) cursor.getString(0) else null
        }
    }.getOrNull()

    /**
     * Build an MBR + FAT32 disk image containing [entries] into [outFile].
     */
    fun buildImage(
        context: Context,
        outFile: File,
        sizeMiB: Int,
        volumeLabel: String,
        entries: List<StagedEntry>,
        onProgress: (stage: String, fraction: Float) -> Unit,
    ) {
        val geom = computeGeometry(sizeMiB)
        val totalBytes = geom.totalSectors * SECTOR_SIZE
        val maxCluster = geom.clusterCount + 1L
        val clusterBytes = geom.clusterBytes
        val childrenByParent = entries.groupBy { it.parentId }

        val cal = Calendar.getInstance()
        val dosDate = packDosDate(cal)
        val dosTime = packDosTime(cal)

        // Track FAT entries sparsely in memory for modified clusters, then write contiguously.
        val fatNext = HashMap<Int, Int>(4096)
        var nextCluster = ROOT_CLUSTER + 1
        var allocatedClusters = 1L // Root cluster #2 reserved initially.

        fun allocCluster(): Int {
            val c = nextCluster++
            if (c.toLong() > maxCluster) {
                error("SD image ($sizeMiB MiB) is out of free space for staged files")
            }
            fatNext[c] = EOC
            allocatedClusters++
            return c
        }

        fun clusterOffset(cluster: Int): Long =
            (geom.dataStartLba + (cluster.toLong() - 2L) * geom.sectorsPerCluster) * SECTOR_SIZE

        val totalFiles = entries.count { !it.isDirectory }.coerceAtLeast(1)
        var filesWritten = 0

        val tmpFile = File(outFile.parentFile, "${outFile.name}.tmp")
        if (tmpFile.exists()) tmpFile.delete()
        tmpFile.parentFile?.mkdirs()

        onProgress("Allocating ${sizeMiB} MiB image…", 0.04f)
        try {
            RandomAccessFile(tmpFile, "rw").use { raf ->
                raf.setLength(totalBytes)
                val ioBuf = ByteArray(64 * 1024)
                val zeroCluster = ByteArray(clusterBytes)

                // Zero root cluster before populating.
                raf.seek(clusterOffset(ROOT_CLUSTER))
                raf.write(zeroCluster)
                fatNext[ROOT_CLUSTER] = EOC

                fun writeDirectory(dirCluster: Int, parentClusterForDotDot: Int, parentId: String?) {
                    val rawEntries = mutableListOf<ByteArray>()
                    val usedShortNames = mutableSetOf<String>()

                    if (dirCluster != ROOT_CLUSTER) {
                        rawEntries.add(
                            buildShortEntry(
                                short11 = ".          ".toByteArray(Charsets.US_ASCII),
                                attr = ATTR_DIRECTORY,
                                firstCluster = dirCluster,
                                fileSize = 0L,
                                dosDate = dosDate,
                                dosTime = dosTime,
                            )
                        )
                        rawEntries.add(
                            buildShortEntry(
                                short11 = "..         ".toByteArray(Charsets.US_ASCII),
                                attr = ATTR_DIRECTORY,
                                firstCluster = parentClusterForDotDot,
                                fileSize = 0L,
                                dosDate = dosDate,
                                dosTime = dosTime,
                            )
                        )
                    }

                    val children = (childrenByParent[parentId] ?: emptyList())
                        .sortedWith(compareBy({ !it.isDirectory }, { it.name.lowercase(Locale.ROOT) }))

                    for (child in children) {
                        val short11 = makeUniqueShortName(child.name, usedShortNames)
                        val needsLfn = needsLongName(child.name, short11)

                        if (child.isDirectory) {
                            val subCluster = allocCluster()
                            raf.seek(clusterOffset(subCluster))
                            raf.write(zeroCluster)
                            if (needsLfn) {
                                rawEntries.addAll(buildLfnEntries(child.name, short11))
                            }
                            rawEntries.add(
                                buildShortEntry(
                                    short11 = short11,
                                    attr = ATTR_DIRECTORY,
                                    firstCluster = subCluster,
                                    fileSize = 0L,
                                    dosDate = dosDate,
                                    dosTime = dosTime,
                                )
                            )
                            val dotDot = if (dirCluster == ROOT_CLUSTER) 0 else dirCluster
                            writeDirectory(subCluster, dotDot, child.id)
                        } else {
                            val uri = child.sourceUri ?: continue
                            val label = if (child.name.length > 28) "…${child.name.takeLast(26)}" else child.name
                            onProgress("Writing $label", 0.08f + 0.80f * (filesWritten.toFloat() / totalFiles))

                            var firstFileCluster = 0
                            var prevCluster = 0
                            var totalWritten = 0L
                            var inClusterOffset = 0

                            context.contentResolver.openInputStream(uri)?.use { input ->
                                while (true) {
                                    val maxRead = minOf(ioBuf.size, clusterBytes - inClusterOffset)
                                    val n = input.read(ioBuf, 0, maxRead)
                                    if (n <= 0) break
                                    if (inClusterOffset == 0) {
                                        val c = allocCluster()
                                        if (firstFileCluster == 0) {
                                            firstFileCluster = c
                                        } else {
                                            fatNext[prevCluster] = c
                                        }
                                        prevCluster = c
                                        raf.seek(clusterOffset(c))
                                    }
                                    raf.write(ioBuf, 0, n)
                                    inClusterOffset += n
                                    totalWritten += n
                                    if (totalWritten > 0xFFFF_FFFFL) {
                                        error("File '${child.name}' exceeds FAT32 4 GiB limit")
                                    }
                                    if (inClusterOffset >= clusterBytes) {
                                        inClusterOffset = 0
                                    }
                                }
                            } ?: error("Cannot read staged file '${child.name}'")

                            if (prevCluster != 0) {
                                fatNext[prevCluster] = EOC
                            }
                            if (needsLfn) {
                                rawEntries.addAll(buildLfnEntries(child.name, short11))
                            }
                            rawEntries.add(
                                buildShortEntry(
                                    short11 = short11,
                                    attr = ATTR_ARCHIVE,
                                    firstCluster = firstFileCluster,
                                    fileSize = totalWritten,
                                    dosDate = dosDate,
                                    dosTime = dosTime,
                                )
                            )
                            filesWritten++
                        }
                    }

                    // Write directory record chain into dirCluster (expanding to extra clusters if needed).
                    val totalBytesDir = rawEntries.size * 32
                    val clustersNeeded = maxOf(1, (totalBytesDir + clusterBytes - 1) / clusterBytes)
                    val chain = IntArray(clustersNeeded)
                    chain[0] = dirCluster
                    for (i in 1 until clustersNeeded) {
                        chain[i] = allocCluster()
                        fatNext[chain[i - 1]] = chain[i]
                    }
                    fatNext[chain.last()] = EOC

                    var recordIdx = 0
                    val clusterBuf = ByteArray(clusterBytes)
                    for (c in chain) {
                        clusterBuf.fill(0)
                        var off = 0
                        while (off + 32 <= clusterBytes && recordIdx < rawEntries.size) {
                            System.arraycopy(rawEntries[recordIdx], 0, clusterBuf, off, 32)
                            off += 32
                            recordIdx++
                        }
                        raf.seek(clusterOffset(c))
                        raf.write(clusterBuf)
                    }
                }

                writeDirectory(ROOT_CLUSTER, 0, null)

                onProgress("Writing FAT tables & MBR…", 0.92f)
                val freeClusters = (geom.clusterCount - allocatedClusters).coerceAtLeast(0L)
                val volId = ((System.currentTimeMillis() and 0xFFFF_FFFFL) xor 0x5C65_31E0L).toInt()
                val label11 = formatVolumeLabel(volumeLabel)

                // Write MBR at LBA 0.
                raf.seek(0L)
                raf.write(buildMbr(geom.partSectors))

                // Write BPB + backup BPB.
                val bpb = buildBpb(geom, volId, label11)
                raf.seek(PART_LBA_START * SECTOR_SIZE)
                raf.write(bpb)
                raf.seek((PART_LBA_START + 6L) * SECTOR_SIZE)
                raf.write(bpb)

                // Write FSInfo + backup FSInfo.
                val fsInfo = buildFsInfo(freeClusters, nextCluster.toLong().coerceAtMost(maxCluster))
                raf.seek((PART_LBA_START + 1L) * SECTOR_SIZE)
                raf.write(fsInfo)
                raf.seek((PART_LBA_START + 7L) * SECTOR_SIZE)
                raf.write(fsInfo)

                // Write FAT1 & FAT2 cleanly in sector-aligned chunks.
                val fatEntriesTotal = (geom.fatSectors * (SECTOR_SIZE / 4)).toInt()
                val chunkEntries = 16_384 // 64 KiB per write
                val chunkBuf = ByteBuffer.allocate(chunkEntries * 4).order(ByteOrder.LITTLE_ENDIAN)
                for (fatIdx in 0 until NUM_FATS) {
                    val fatBase = (geom.fat1Lba + fatIdx * geom.fatSectors) * SECTOR_SIZE
                    raf.seek(fatBase)
                    var entryIdx = 0
                    while (entryIdx < fatEntriesTotal) {
                        val count = minOf(chunkEntries, fatEntriesTotal - entryIdx)
                        chunkBuf.clear()
                        for (k in 0 until count) {
                            val cl = entryIdx + k
                            val v = when (cl) {
                                0 -> 0x0FFFFFF8
                                1 -> 0x0FFFFFFF
                                else -> fatNext[cl] ?: 0
                            }
                            chunkBuf.putInt(v)
                        }
                        raf.write(chunkBuf.array(), 0, count * 4)
                        entryIdx += count
                    }
                }
            }

            if (outFile.exists()) outFile.delete()
            if (!tmpFile.renameTo(outFile)) {
                tmpFile.copyTo(outFile, overwrite = true)
                tmpFile.delete()
            }
            onProgress("Done (${sizeMiB} MiB, $filesWritten files)", 1f)
        } catch (t: Throwable) {
            tmpFile.delete()
            throw t
        }
    }

    private fun buildMbr(partSectors: Long): ByteArray {
        val sec = ByteArray(SECTOR_SIZE)
        val bb = ByteBuffer.wrap(sec).order(ByteOrder.LITTLE_ENDIAN)
        sec[446] = 0x00 // status
        sec[447] = 0x20; sec[448] = 0x21; sec[449] = 0x00 // CHS start for LBA 2048
        sec[450] = 0x0C // FAT32 LBA
        sec[451] = 0xFE.toByte(); sec[452] = 0xFF.toByte(); sec[453] = 0xFF.toByte() // CHS end
        bb.putInt(454, PART_LBA_START.toInt())
        bb.putInt(458, partSectors.toInt())
        sec[510] = 0x55
        sec[511] = 0xAA.toByte()
        return sec
    }

    private fun buildBpb(geom: Geometry, volId: Int, label11: ByteArray): ByteArray {
        val sec = ByteArray(SECTOR_SIZE)
        val bb = ByteBuffer.wrap(sec).order(ByteOrder.LITTLE_ENDIAN)
        sec[0] = 0xEB.toByte()
        sec[1] = 0x58
        sec[2] = 0x90.toByte()
        System.arraycopy("SC6531EM".toByteArray(Charsets.US_ASCII), 0, sec, 3, 8)
        bb.putShort(11, SECTOR_SIZE.toShort())
        sec[13] = geom.sectorsPerCluster.toByte()
        bb.putShort(14, RESERVED_SECTORS.toShort())
        sec[16] = NUM_FATS.toByte()
        bb.putShort(17, 0) // rootEntCnt
        bb.putShort(19, 0) // totSec16
        sec[21] = 0xF8.toByte() // media
        bb.putShort(22, 0) // FATSz16
        bb.putShort(24, 63) // secPerTrk
        bb.putShort(26, 255) // numHeads
        bb.putInt(28, PART_LBA_START.toInt()) // hiddSec
        bb.putInt(32, geom.partSectors.toInt()) // totSec32
        bb.putInt(36, geom.fatSectors.toInt()) // FATSz32
        bb.putShort(40, 0) // extFlags
        bb.putShort(42, 0) // FSVer
        bb.putInt(44, ROOT_CLUSTER) // rootClus
        bb.putShort(48, 1) // FSInfo
        bb.putShort(50, 6) // bkBootSec
        sec[64] = 0x80.toByte() // drvNum
        sec[66] = 0x29 // bootSig
        bb.putInt(67, volId)
        System.arraycopy(label11, 0, sec, 71, 11)
        System.arraycopy("FAT32   ".toByteArray(Charsets.US_ASCII), 0, sec, 82, 8)
        sec[510] = 0x55
        sec[511] = 0xAA.toByte()
        return sec
    }

    private fun buildFsInfo(freeClusters: Long, nextFree: Long): ByteArray {
        val sec = ByteArray(SECTOR_SIZE)
        val bb = ByteBuffer.wrap(sec).order(ByteOrder.LITTLE_ENDIAN)
        bb.putInt(0, 0x41615252)
        bb.putInt(484, 0x61417272)
        bb.putInt(488, freeClusters.toInt())
        bb.putInt(492, nextFree.toInt())
        bb.putInt(508, 0xAA550000.toInt())
        return sec
    }

    private fun formatVolumeLabel(raw: String): ByteArray {
        val clean = raw.uppercase(Locale.ROOT)
            .filter { it in 'A'..'Z' || it in '0'..'9' || it == ' ' || it == '_' || it == '-' }
            .take(11)
            .ifBlank { "SC6531SD" }
            .padEnd(11, ' ')
        return clean.toByteArray(Charsets.US_ASCII)
    }

    private fun buildShortEntry(
        short11: ByteArray,
        attr: Int,
        firstCluster: Int,
        fileSize: Long,
        dosDate: Int,
        dosTime: Int,
    ): ByteArray {
        val entry = ByteArray(32)
        val bb = ByteBuffer.wrap(entry).order(ByteOrder.LITTLE_ENDIAN)
        System.arraycopy(short11, 0, entry, 0, 11)
        entry[11] = attr.toByte()
        bb.putShort(14, dosTime.toShort())
        bb.putShort(16, dosDate.toShort())
        bb.putShort(18, dosDate.toShort())
        bb.putShort(20, ((firstCluster ushr 16) and 0xFFFF).toShort())
        bb.putShort(22, dosTime.toShort())
        bb.putShort(24, dosDate.toShort())
        bb.putShort(26, (firstCluster and 0xFFFF).toShort())
        bb.putInt(28, (fileSize and 0xFFFF_FFFFL).toInt())
        return entry
    }

    private fun lfnChecksum(short11: ByteArray): Int {
        var sum = 0
        for (i in 0 until 11) {
            sum = (((sum and 1) shl 7) + (sum ushr 1) + (short11[i].toInt() and 0xFF)) and 0xFF
        }
        return sum
    }

    private fun buildLfnEntries(longName: String, short11: ByteArray): List<ByteArray> {
        val checksum = lfnChecksum(short11)
        val utf16 = longName.map { it.code }.toMutableList()
        // Append NUL terminator if not aligned to 13 code units.
        if (utf16.size % 13 != 0) {
            utf16.add(0)
            while (utf16.size % 13 != 0) {
                utf16.add(0xFFFF)
            }
        }
        val numEntries = utf16.size / 13
        val result = ArrayList<ByteArray>(numEntries)
        // Written in reverse sequence order (last chunk first with 0x40 marker).
        for (seq in numEntries downTo 1) {
            val e = ByteArray(32)
            val bb = ByteBuffer.wrap(e).order(ByteOrder.LITTLE_ENDIAN)
            e[0] = (seq or if (seq == numEntries) 0x40 else 0).toByte()
            e[11] = ATTR_LFN.toByte()
            e[12] = 0
            e[13] = checksum.toByte()
            bb.putShort(26, 0)
            val baseIdx = (seq - 1) * 13
            val charOffsets = intArrayOf(1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30)
            for (k in 0 until 13) {
                bb.putShort(charOffsets[k], utf16[baseIdx + k].toShort())
            }
            result.add(e)
        }
        return result
    }

    private fun isShortChar(c: Char): Boolean =
        c in 'A'..'Z' || c in '0'..'9' || c in "$%'-_@~`!(){}^#&"

    private fun sanitizeShortPart(part: String, maxLen: Int): String {
        val sb = StringBuilder(maxLen)
        for (ch in part.uppercase(Locale.ROOT)) {
            if (ch == ' ' || ch == '.') continue
            sb.append(if (isShortChar(ch)) ch else '_')
            if (sb.length >= maxLen) break
        }
        return sb.toString()
    }

    private fun needsLongName(original: String, short11: ByteArray): Boolean {
        val base = String(short11, 0, 8, Charsets.US_ASCII).trimEnd(' ')
        val ext = String(short11, 8, 3, Charsets.US_ASCII).trimEnd(' ')
        val reconstructed = if (ext.isEmpty()) base else "$base.$ext"
        return reconstructed != original
    }

    private fun makeUniqueShortName(name: String, used: MutableSet<String>): ByteArray {
        val dot = name.lastIndexOf('.')
        val rawBase = if (dot > 0) name.substring(0, dot) else name
        val rawExt = if (dot > 0) name.substring(dot + 1) else ""
        val cleanBase = sanitizeShortPart(rawBase, 8).ifBlank { "FILE" }
        val cleanExt = sanitizeShortPart(rawExt, 3)

        val exactFit = rawBase.uppercase(Locale.ROOT) == cleanBase &&
            rawExt.uppercase(Locale.ROOT) == cleanExt &&
            rawBase.length <= 8 &&
            rawExt.length <= 3 &&
            !rawBase.contains(' ') &&
            !rawExt.contains(' ')

        val firstCandidate = cleanBase.padEnd(8, ' ') + cleanExt.padEnd(3, ' ')
        if (exactFit && used.add(firstCandidate)) {
            return firstCandidate.toByteArray(Charsets.US_ASCII)
        }

        // Lossy / collision fallback with ~N numeric tail.
        var n = 1
        while (n < 999999) {
            val tail = "~$n"
            val stemMax = (8 - tail.length).coerceAtLeast(1)
            val stem = cleanBase.take(stemMax) + tail
            val cand = stem.padEnd(8, ' ') + cleanExt.padEnd(3, ' ')
            if (used.add(cand)) {
                return cand.toByteArray(Charsets.US_ASCII)
            }
            n++
        }
        error("Unable to allocate unique 8.3 name for '$name'")
    }

    private fun packDosDate(cal: Calendar): Int {
        val year = (cal.get(Calendar.YEAR) - 1980).coerceIn(0, 127)
        val month = (cal.get(Calendar.MONTH) + 1).coerceIn(1, 12)
        val day = cal.get(Calendar.DAY_OF_MONTH).coerceIn(1, 31)
        return (year shl 9) or (month shl 5) or day
    }

    private fun packDosTime(cal: Calendar): Int {
        val hour = cal.get(Calendar.HOUR_OF_DAY).coerceIn(0, 23)
        val minute = cal.get(Calendar.MINUTE).coerceIn(0, 59)
        val second = (cal.get(Calendar.SECOND) / 2).coerceIn(0, 29)
        return (hour shl 11) or (minute shl 5) or second
    }

    /* ---------------------------------------------------------------------- */
    /* Read / Unpack existing MBR-partitioned or superfloppy FAT32 images     */
    /* ---------------------------------------------------------------------- */

    data class UnpackedImage(
        val sizeMiB: Int,
        val volumeLabel: String,
        val isMbr: Boolean,
        val entries: List<StagedEntry>,
        val extractDir: File,
    )

    /**
     * Parse an existing MBR-partitioned (type `0x0B`/`0x0C`) or superfloppy FAT32 `.img`
     * and stream-extract all files into [extractDir] (keeping memory usage flat).
     * Returned [StagedEntry] items reference extracted temp files via `Uri.fromFile(...)`.
     */
    fun unpackImage(
        imageFile: File,
        extractDir: File,
        onProgress: (stage: String, fraction: Float) -> Unit,
    ): UnpackedImage {
        if (!imageFile.isFile) error("Image file not found: ${imageFile.name}")
        if (extractDir.exists()) extractDir.deleteRecursively()
        extractDir.mkdirs()

        val sizeMiB = ((imageFile.length() + (1024L * 1024L - 1L)) / (1024L * 1024L))
            .toInt()
            .coerceIn(32, 2048)

        RandomAccessFile(imageFile, "r").use { raf ->
            val sec0 = ByteArray(SECTOR_SIZE)
            raf.seek(0L)
            raf.readFully(sec0)
            val bb0 = ByteBuffer.wrap(sec0).order(ByteOrder.LITTLE_ENDIAN)

            var partLba = 0L
            var isMbr = false
            val sig = bb0.getShort(510).toInt() and 0xFFFF
            if (sig == 0xAA55) {
                for (i in 0 until 4) {
                    val off = 446 + i * 16
                    val partType = sec0[off + 4].toInt() and 0xFF
                    val lbaStart = bb0.getInt(off + 8).toLong() and 0xFFFF_FFFFL
                    val lbaCount = bb0.getInt(off + 12).toLong() and 0xFFFF_FFFFL
                    if ((partType == 0x0B || partType == 0x0C) && lbaStart > 0L && lbaCount > 0L) {
                        partLba = lbaStart
                        isMbr = true
                        break
                    }
                }
            }

            val bpb = if (isMbr) {
                ByteArray(SECTOR_SIZE).also {
                    raf.seek(partLba * SECTOR_SIZE)
                    raf.readFully(it)
                }
            } else {
                sec0
            }
            val bpbBb = ByteBuffer.wrap(bpb).order(ByteOrder.LITTLE_ENDIAN)
            val bytesPerSec = bpbBb.getShort(11).toInt() and 0xFFFF
            val secPerClus = bpb[13].toInt() and 0xFF
            val rsvdSecCnt = bpbBb.getShort(14).toInt() and 0xFFFF
            val numFATs = bpb[16].toInt() and 0xFF
            val fatSz16 = bpbBb.getShort(22).toInt() and 0xFFFF
            val fatSz32 = bpbBb.getInt(36).toLong() and 0xFFFF_FFFFL
            val rootClus = bpbBb.getInt(44).toLong() and 0xFFFF_FFFFL
            val fsType = String(bpb, 82, 8, Charsets.US_ASCII)

            if (bytesPerSec != 512 || secPerClus <= 0 || (secPerClus and (secPerClus - 1)) != 0 ||
                numFATs <= 0 || fatSz16 != 0 || fatSz32 == 0L || rootClus < 2L
            ) {
                error("Not a valid FAT32 image (fs='$fsType', bps=$bytesPerSec, spc=$secPerClus)")
            }

            val volumeLabel = String(bpb, 71, 11, Charsets.US_ASCII).trim().ifBlank { "SC6531SD" }
            val fat1Offset = (partLba + rsvdSecCnt.toLong()) * bytesPerSec.toLong()
            val dataOffset = fat1Offset + (numFATs.toLong() * fatSz32) * bytesPerSec.toLong()
            val clusterBytes = secPerClus * bytesPerSec
            val fileLen = raf.length()
            val ioBuf = ByteArray(32 * 1024)
            val fatReadBuf = ByteArray(4)
            val entries = mutableListOf<StagedEntry>()
            var extractedFiles = 0

            fun nextCluster(cluster: Int): Int {
                val off = fat1Offset + cluster.toLong() * 4L
                if (off < 0L || off + 4L > fileLen) return EOC
                raf.seek(off)
                raf.readFully(fatReadBuf)
                return ByteBuffer.wrap(fatReadBuf).order(ByteOrder.LITTLE_ENDIAN).getInt(0) and 0x0FFF_FFFF
            }

            fun clusterChain(start: Int): List<Int> {
                val chain = mutableListOf<Int>()
                val visited = HashSet<Int>()
                var cur = start and 0x0FFF_FFFF
                while (cur in 2..0x0FFF_FFF7 && visited.add(cur)) {
                    val cOff = dataOffset + (cur.toLong() - 2L) * clusterBytes.toLong()
                    if (cOff < 0L || cOff + clusterBytes > fileLen) break
                    chain.add(cur)
                    cur = nextCluster(cur)
                }
                return chain
            }

            fun walkDir(dirCluster: Int, parentId: String?, hostDir: File) {
                val chain = clusterChain(dirCluster)
                val lfnParts = ArrayList<Pair<Int, String>>()
                var lfnExpectedChecksum = -1
                val entryBuf = ByteArray(32)

                for (cluster in chain) {
                    val cBuf = ByteArray(clusterBytes)
                    raf.seek(dataOffset + (cluster.toLong() - 2L) * clusterBytes.toLong())
                    raf.readFully(cBuf)

                    var off = 0
                    while (off + 32 <= clusterBytes) {
                        System.arraycopy(cBuf, off, entryBuf, 0, 32)
                        off += 32

                        val first = entryBuf[0].toInt() and 0xFF
                        if (first == 0x00) return // End of directory
                        if (first == 0xE5) {
                            lfnParts.clear()
                            lfnExpectedChecksum = -1
                            continue
                        }

                        val attr = entryBuf[11].toInt() and 0xFF
                        if (attr == ATTR_LFN) {
                            val seqByte = first
                            val seq = seqByte and 0x3F
                            val isStart = (seqByte and 0x40) != 0
                            val csum = entryBuf[13].toInt() and 0xFF
                            if (isStart) {
                                lfnParts.clear()
                                lfnExpectedChecksum = csum
                            } else if (csum != lfnExpectedChecksum) {
                                lfnParts.clear()
                                lfnExpectedChecksum = -1
                                continue
                            }
                            if (seq > 0) {
                                lfnParts.add(seq to decodeLfnChunk(entryBuf))
                            }
                            continue
                        }

                        // Skip volume label entries.
                        if ((attr and 0x08) != 0) {
                            lfnParts.clear()
                            lfnExpectedChecksum = -1
                            continue
                        }

                        val short11 = entryBuf.copyOfRange(0, 11)
                        val name = if (lfnParts.isNotEmpty() && lfnExpectedChecksum == lfnChecksum(short11)) {
                            lfnParts.sortedBy { it.first }
                                .joinToString("") { it.second }
                                .trimEnd('\u0000', '\uFFFF')
                                .ifBlank { decodeShortName(short11, entryBuf[12].toInt() and 0xFF) }
                        } else {
                            decodeShortName(short11, entryBuf[12].toInt() and 0xFF)
                        }
                        lfnParts.clear()
                        lfnExpectedChecksum = -1

                        if (name == "." || name == ".." || name.isBlank()) continue

                        val eBb = ByteBuffer.wrap(entryBuf).order(ByteOrder.LITTLE_ENDIAN)
                        val clusHi = eBb.getShort(20).toInt() and 0xFFFF
                        val clusLo = eBb.getShort(26).toInt() and 0xFFFF
                        val firstClus = (clusHi shl 16) or clusLo
                        val fSize = eBb.getInt(28).toLong() and 0xFFFF_FFFFL

                        val safeHostName = name.replace(Regex("[\\\\/:*?\"<>|]"), "_")
                        if ((attr and ATTR_DIRECTORY) != 0) {
                            val subHost = File(hostDir, "${safeHostName}_${entries.size}")
                            subHost.mkdirs()
                            val dirEntry = StagedEntry(
                                name = name,
                                isDirectory = true,
                                parentId = parentId,
                            )
                            entries.add(dirEntry)
                            if (firstClus >= 2) {
                                walkDir(firstClus, dirEntry.id, subHost)
                            }
                        } else {
                            val outHost = File(hostDir, "${entries.size}_$safeHostName")
                            outHost.parentFile?.mkdirs()
                            var remaining = fSize
                            outHost.outputStream().use { fos ->
                                if (firstClus >= 2 && remaining > 0L) {
                                    for (fc in clusterChain(firstClus)) {
                                        if (remaining <= 0L) break
                                        raf.seek(dataOffset + (fc.toLong() - 2L) * clusterBytes.toLong())
                                        var leftInClus = minOf(remaining, clusterBytes.toLong()).toInt()
                                        while (leftInClus > 0) {
                                            val chunk = minOf(leftInClus, ioBuf.size)
                                            val read = raf.read(ioBuf, 0, chunk)
                                            if (read <= 0) break
                                            fos.write(ioBuf, 0, read)
                                            leftInClus -= read
                                            remaining -= read.toLong()
                                        }
                                    }
                                }
                            }
                            entries.add(
                                StagedEntry(
                                    name = name,
                                    isDirectory = false,
                                    parentId = parentId,
                                    sourceUri = Uri.fromFile(outHost),
                                    sizeBytes = outHost.length(),
                                )
                            )
                            extractedFiles++
                            if (extractedFiles % 8 == 0) {
                                onProgress("Unpacked $extractedFiles files…", 0.5f)
                            }
                        }
                    }
                }
            }

            onProgress("Reading FAT32 directory tree…", 0.1f)
            walkDir(rootClus.toInt(), null, extractDir)
            onProgress("Loaded ${entries.count { !it.isDirectory }} files", 1f)
            return UnpackedImage(
                sizeMiB = sizeMiB,
                volumeLabel = volumeLabel,
                isMbr = isMbr,
                entries = entries,
                extractDir = extractDir,
            )
        }
    }

    private fun decodeLfnChunk(entry: ByteArray): String {
        val bb = ByteBuffer.wrap(entry).order(ByteOrder.LITTLE_ENDIAN)
        val offsets = intArrayOf(1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30)
        val sb = StringBuilder(13)
        for (o in offsets) {
            val ch = bb.getShort(o).toInt() and 0xFFFF
            if (ch == 0x0000 || ch == 0xFFFF) break
            sb.append(ch.toChar())
        }
        return sb.toString()
    }

    private fun decodeShortName(short11: ByteArray, ntRes: Int): String {
        var base = String(short11, 0, 8, Charsets.US_ASCII).trimEnd(' ')
        var ext = String(short11, 8, 3, Charsets.US_ASCII).trimEnd(' ')
        if ((ntRes and 0x08) != 0) base = base.lowercase(Locale.ROOT)
        if ((ntRes and 0x10) != 0) ext = ext.lowercase(Locale.ROOT)
        return if (ext.isEmpty()) base else "$base.$ext"
    }
}
