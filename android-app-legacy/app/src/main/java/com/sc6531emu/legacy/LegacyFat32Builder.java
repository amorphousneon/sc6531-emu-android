package com.sc6531emu.legacy;

import android.content.Context;
import android.net.Uri;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.RandomAccessFile;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.Charset;
import java.util.ArrayList;
import java.util.Calendar;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/**
 * Pure-Java, zero-dependency MBR + FAT32 (VFAT LFN + 8.3) SD image builder
 * mirroring `Fat32Builder.kt` from `android-app`. Streams files directly via
 * [RandomAccessFile] with a small 16 KiB buffer so 1 GB RAM devices stay safe.
 */
final class LegacyFat32Builder {
    private static final int SECTOR_SIZE = 512;
    private static final long PART_LBA_START = 2048L;
    private static final int RESERVED_SECTORS = 32;
    private static final int NUM_FATS = 2;
    private static final int ROOT_CLUSTER = 2;
    private static final int ATTR_LFN = 0x0F;
    private static final int ATTR_DIRECTORY = 0x10;
    private static final int ATTR_ARCHIVE = 0x20;
    private static final int EOC = 0x0FFFFFFF;
    private static final Charset US_ASCII = Charset.forName("US-ASCII");

    interface ProgressCallback {
        void onProgress(String stage, int percent);
    }

    static final class StagedEntry {
        final String id;
        String name;
        final boolean isDirectory;
        final String parentId;
        final Uri sourceUri;
        final long sizeBytes;

        StagedEntry(String name, boolean isDirectory, String parentId, Uri sourceUri, long sizeBytes) {
            this.id = UUID.randomUUID().toString();
            this.name = name;
            this.isDirectory = isDirectory;
            this.parentId = parentId;
            this.sourceUri = sourceUri;
            this.sizeBytes = sizeBytes;
        }
    }

    static final class Geometry {
        final long totalSectors;
        final long partSectors;
        final int sectorsPerCluster;
        final long fatSectors;
        final long clusterCount;
        final int clusterBytes;
        final long fat1Lba;
        final long dataStartLba;

        Geometry(long totalSectors, long partSectors, int spc, long fatSectors, long clusterCount) {
            this.totalSectors = totalSectors;
            this.partSectors = partSectors;
            this.sectorsPerCluster = spc;
            this.fatSectors = fatSectors;
            this.clusterCount = clusterCount;
            this.clusterBytes = spc * SECTOR_SIZE;
            this.fat1Lba = PART_LBA_START + RESERVED_SECTORS;
            this.dataStartLba = fat1Lba + fatSectors * NUM_FATS;
        }
    }

    private LegacyFat32Builder() {}

    static Geometry computeGeometry(int sizeMiB) {
        int clamped = Math.max(32, Math.min(2048, sizeMiB));
        long totalSectors = clamped * 2048L;
        long partSectors = totalSectors - PART_LBA_START;
        int[] candidates = new int[] { 8, 4, 2, 1 };
        for (int spc : candidates) {
            Geometry g = solveForSpc(totalSectors, partSectors, spc);
            if (g.clusterCount >= 65525L) {
                return g;
            }
        }
        return solveForSpc(totalSectors, partSectors, 1);
    }

    private static Geometry solveForSpc(long totalSectors, long partSectors, int spc) {
        long fatSectors = 128L;
        for (int i = 0; i < 12; i++) {
            long dataSectors = Math.max(0L, partSectors - RESERVED_SECTORS - fatSectors * NUM_FATS);
            long clusters = dataSectors / spc;
            long needed = ((clusters + 2L) * 4L + SECTOR_SIZE - 1L) / SECTOR_SIZE;
            if (needed == fatSectors) {
                return new Geometry(totalSectors, partSectors, spc, fatSectors, clusters);
            }
            fatSectors = needed;
        }
        long dataSectors = Math.max(0L, partSectors - RESERVED_SECTORS - fatSectors * NUM_FATS);
        return new Geometry(totalSectors, partSectors, spc, fatSectors, dataSectors / spc);
    }

    static String validateName(String raw) {
        if (raw == null) return "Name cannot be empty";
        String trimmed = raw.trim();
        if (trimmed.isEmpty()) return "Name cannot be empty";
        if (".".equals(trimmed) || "..".equals(trimmed)) return "Reserved name";
        if (trimmed.length() > 200) return "Name too long";
        for (int i = 0; i < trimmed.length(); i++) {
            char ch = trimmed.charAt(i);
            if (ch < 0x20 || "\\/:*?\"<>|".indexOf(ch) >= 0) {
                return "Invalid FAT32 character";
            }
        }
        if (trimmed.endsWith(".")) return "Name cannot end with '.'";
        return null;
    }

    static void buildImage(
            Context context,
            File outFile,
            int sizeMiB,
            String volumeLabel,
            List<StagedEntry> entries,
            ProgressCallback progress
    ) throws IOException {
        final Geometry geom = computeGeometry(sizeMiB);
        final long totalBytes = geom.totalSectors * SECTOR_SIZE;
        final long maxCluster = geom.clusterCount + 1L;
        final int clusterBytes = geom.clusterBytes;

        final Map<String, List<StagedEntry>> childrenByParent = new HashMap<String, List<StagedEntry>>();
        int totalFiles = 0;
        for (StagedEntry e : entries) {
            List<StagedEntry> list = childrenByParent.get(e.parentId);
            if (list == null) {
                list = new ArrayList<StagedEntry>();
                childrenByParent.put(e.parentId, list);
            }
            list.add(e);
            if (!e.isDirectory) totalFiles++;
        }
        final int denomFiles = Math.max(1, totalFiles);

        Calendar cal = Calendar.getInstance();
        final int dosDate = packDosDate(cal);
        final int dosTime = packDosTime(cal);

        final Map<Integer, Integer> fatNext = new HashMap<Integer, Integer>(2048);
        final int[] state = new int[] { ROOT_CLUSTER + 1, 1, 0 }; // nextCluster, allocatedClusters, filesWritten

        File parent = outFile.getParentFile();
        if (parent != null && !parent.exists()) parent.mkdirs();
        File tmpFile = new File(parent, outFile.getName() + ".tmp");
        if (tmpFile.exists()) tmpFile.delete();

        if (progress != null) progress.onProgress("Allocating " + sizeMiB + " MiB image...", 5);
        RandomAccessFile raf = null;
        try {
            raf = new RandomAccessFile(tmpFile, "rw");
            raf.setLength(totalBytes);
            byte[] ioBuf = new byte[16 * 1024];
            byte[] zeroCluster = new byte[clusterBytes];

            raf.seek(clusterOffset(geom, ROOT_CLUSTER));
            raf.write(zeroCluster);
            fatNext.put(ROOT_CLUSTER, EOC);

            writeDirectory(
                    context, raf, geom, maxCluster, clusterBytes,
                    ROOT_CLUSTER, 0, null, childrenByParent,
                    fatNext, state, ioBuf, zeroCluster,
                    dosDate, dosTime, denomFiles, progress
            );

            if (progress != null) progress.onProgress("Writing FAT tables & MBR...", 92);
            long freeClusters = Math.max(0L, geom.clusterCount - state[1]);
            int volId = (int) ((System.currentTimeMillis() & 0xFFFFFFFFL) ^ 0x5C6531E0L);
            byte[] label11 = formatVolumeLabel(volumeLabel);

            raf.seek(0L);
            raf.write(buildMbr(geom.partSectors));

            byte[] bpb = buildBpb(geom, volId, label11);
            raf.seek(PART_LBA_START * SECTOR_SIZE);
            raf.write(bpb);
            raf.seek((PART_LBA_START + 6L) * SECTOR_SIZE);
            raf.write(bpb);

            byte[] fsInfo = buildFsInfo(freeClusters, Math.min((long) state[0], maxCluster));
            raf.seek((PART_LBA_START + 1L) * SECTOR_SIZE);
            raf.write(fsInfo);
            raf.seek((PART_LBA_START + 7L) * SECTOR_SIZE);
            raf.write(fsInfo);

            int fatEntriesTotal = (int) (geom.fatSectors * (SECTOR_SIZE / 4));
            int chunkEntries = 8192;
            ByteBuffer chunkBuf = ByteBuffer.allocate(chunkEntries * 4).order(ByteOrder.LITTLE_ENDIAN);
            for (int fatIdx = 0; fatIdx < NUM_FATS; fatIdx++) {
                long fatBase = (geom.fat1Lba + fatIdx * geom.fatSectors) * SECTOR_SIZE;
                raf.seek(fatBase);
                int idx = 0;
                while (idx < fatEntriesTotal) {
                    int count = Math.min(chunkEntries, fatEntriesTotal - idx);
                    chunkBuf.clear();
                    for (int k = 0; k < count; k++) {
                        int cl = idx + k;
                        int v;
                        if (cl == 0) v = 0x0FFFFFF8;
                        else if (cl == 1) v = 0x0FFFFFFF;
                        else {
                            Integer next = fatNext.get(cl);
                            v = next != null ? next : 0;
                        }
                        chunkBuf.putInt(v);
                    }
                    raf.write(chunkBuf.array(), 0, count * 4);
                    idx += count;
                }
            }
            raf.close();
            raf = null;

            if (outFile.exists()) outFile.delete();
            if (!tmpFile.renameTo(outFile)) {
                copyFile(tmpFile, outFile);
                tmpFile.delete();
            }
            if (progress != null) progress.onProgress("Done (" + sizeMiB + " MiB)", 100);
        } catch (IOException e) {
            tmpFile.delete();
            throw e;
        } catch (RuntimeException e) {
            tmpFile.delete();
            throw new IOException(e.getMessage(), e);
        } finally {
            if (raf != null) {
                try { raf.close(); } catch (IOException ignored) {}
            }
        }
    }

    static void copyToStream(File src, OutputStream dst) throws IOException {
        java.io.FileInputStream in = new java.io.FileInputStream(src);
        try {
            byte[] buf = new byte[16 * 1024];
            int n;
            while ((n = in.read(buf)) > 0) {
                dst.write(buf, 0, n);
            }
        } finally {
            in.close();
        }
    }

    private static void copyFile(File src, File dst) throws IOException {
        java.io.FileOutputStream out = new java.io.FileOutputStream(dst);
        try {
            copyToStream(src, out);
        } finally {
            out.close();
        }
    }

    private static int allocCluster(int[] state, long maxCluster, Map<Integer, Integer> fatNext) throws IOException {
        int c = state[0]++;
        if (c > maxCluster) {
            throw new IOException("SD image ran out of free space for staged files");
        }
        fatNext.put(c, EOC);
        state[1]++;
        return c;
    }

    private static long clusterOffset(Geometry geom, int cluster) {
        return (geom.dataStartLba + (cluster - 2L) * geom.sectorsPerCluster) * SECTOR_SIZE;
    }

    private static void writeDirectory(
            Context context,
            RandomAccessFile raf,
            Geometry geom,
            long maxCluster,
            int clusterBytes,
            int dirCluster,
            int parentClusterForDotDot,
            String parentId,
            Map<String, List<StagedEntry>> childrenByParent,
            Map<Integer, Integer> fatNext,
            int[] state,
            byte[] ioBuf,
            byte[] zeroCluster,
            int dosDate,
            int dosTime,
            int denomFiles,
            ProgressCallback progress
    ) throws IOException {
        List<byte[]> rawEntries = new ArrayList<byte[]>();
        Set<String> usedShortNames = new HashSet<String>();

        if (dirCluster != ROOT_CLUSTER) {
            rawEntries.add(buildShortEntry(".          ".getBytes(US_ASCII), ATTR_DIRECTORY, dirCluster, 0L, dosDate, dosTime));
            rawEntries.add(buildShortEntry("..         ".getBytes(US_ASCII), ATTR_DIRECTORY, parentClusterForDotDot, 0L, dosDate, dosTime));
        }

        List<StagedEntry> children = childrenByParent.get(parentId);
        if (children != null) {
            Collections.sort(children, new Comparator<StagedEntry>() {
                @Override
                public int compare(StagedEntry a, StagedEntry b) {
                    if (a.isDirectory != b.isDirectory) return a.isDirectory ? -1 : 1;
                    return a.name.toLowerCase(Locale.ROOT).compareTo(b.name.toLowerCase(Locale.ROOT));
                }
            });

            for (StagedEntry child : children) {
                byte[] short11 = makeUniqueShortName(child.name, usedShortNames);
                boolean needsLfn = needsLongName(child.name, short11);

                if (child.isDirectory) {
                    int subCluster = allocCluster(state, maxCluster, fatNext);
                    raf.seek(clusterOffset(geom, subCluster));
                    raf.write(zeroCluster);
                    if (needsLfn) rawEntries.addAll(buildLfnEntries(child.name, short11));
                    rawEntries.add(buildShortEntry(short11, ATTR_DIRECTORY, subCluster, 0L, dosDate, dosTime));
                    int dotDot = (dirCluster == ROOT_CLUSTER) ? 0 : dirCluster;
                    writeDirectory(
                            context, raf, geom, maxCluster, clusterBytes,
                            subCluster, dotDot, child.id, childrenByParent,
                            fatNext, state, ioBuf, zeroCluster,
                            dosDate, dosTime, denomFiles, progress
                    );
                } else if (child.sourceUri != null) {
                    if (progress != null) {
                        int pct = 8 + (int) (80f * state[2] / denomFiles);
                        progress.onProgress("Writing " + child.name, pct);
                    }
                    int firstCluster = 0;
                    int prevCluster = 0;
                    long totalWritten = 0L;
                    int inClusterOffset = 0;
                    InputStream in = context.getContentResolver().openInputStream(child.sourceUri);
                    if (in == null) {
                        throw new IOException("Cannot read staged file: " + child.name);
                    }
                    try {
                        while (true) {
                            int maxRead = Math.min(ioBuf.length, clusterBytes - inClusterOffset);
                            int n = in.read(ioBuf, 0, maxRead);
                            if (n <= 0) break;
                            if (inClusterOffset == 0) {
                                int c = allocCluster(state, maxCluster, fatNext);
                                if (firstCluster == 0) firstCluster = c;
                                else fatNext.put(prevCluster, c);
                                prevCluster = c;
                                raf.seek(clusterOffset(geom, c));
                            }
                            raf.write(ioBuf, 0, n);
                            inClusterOffset += n;
                            totalWritten += n;
                            if (totalWritten > 0xFFFFFFFFL) {
                                throw new IOException("File exceeds FAT32 4 GiB limit: " + child.name);
                            }
                            if (inClusterOffset >= clusterBytes) {
                                inClusterOffset = 0;
                            }
                        }
                    } finally {
                        in.close();
                    }
                    if (prevCluster != 0) fatNext.put(prevCluster, EOC);
                    if (needsLfn) rawEntries.addAll(buildLfnEntries(child.name, short11));
                    rawEntries.add(buildShortEntry(short11, ATTR_ARCHIVE, firstCluster, totalWritten, dosDate, dosTime));
                    state[2]++;
                }
            }
        }

        int totalDirBytes = rawEntries.size() * 32;
        int clustersNeeded = Math.max(1, (totalDirBytes + clusterBytes - 1) / clusterBytes);
        int[] chain = new int[clustersNeeded];
        chain[0] = dirCluster;
        for (int i = 1; i < clustersNeeded; i++) {
            chain[i] = allocCluster(state, maxCluster, fatNext);
            fatNext.put(chain[i - 1], chain[i]);
        }
        fatNext.put(chain[clustersNeeded - 1], EOC);

        int recIdx = 0;
        byte[] clusterBuf = new byte[clusterBytes];
        for (int c : chain) {
            java.util.Arrays.fill(clusterBuf, (byte) 0);
            int off = 0;
            while (off + 32 <= clusterBytes && recIdx < rawEntries.size()) {
                System.arraycopy(rawEntries.get(recIdx), 0, clusterBuf, off, 32);
                off += 32;
                recIdx++;
            }
            raf.seek(clusterOffset(geom, c));
            raf.write(clusterBuf);
        }
    }

    private static byte[] buildMbr(long partSectors) {
        byte[] sec = new byte[SECTOR_SIZE];
        ByteBuffer bb = ByteBuffer.wrap(sec).order(ByteOrder.LITTLE_ENDIAN);
        sec[446] = 0x00;
        sec[447] = 0x20; sec[448] = 0x21; sec[449] = 0x00;
        sec[450] = 0x0C; // FAT32 LBA
        sec[451] = (byte) 0xFE; sec[452] = (byte) 0xFF; sec[453] = (byte) 0xFF;
        bb.putInt(454, (int) PART_LBA_START);
        bb.putInt(458, (int) partSectors);
        sec[510] = 0x55;
        sec[511] = (byte) 0xAA;
        return sec;
    }

    private static byte[] buildBpb(Geometry geom, int volId, byte[] label11) {
        byte[] sec = new byte[SECTOR_SIZE];
        ByteBuffer bb = ByteBuffer.wrap(sec).order(ByteOrder.LITTLE_ENDIAN);
        sec[0] = (byte) 0xEB; sec[1] = 0x58; sec[2] = (byte) 0x90;
        System.arraycopy("SC6531EM".getBytes(US_ASCII), 0, sec, 3, 8);
        bb.putShort(11, (short) SECTOR_SIZE);
        sec[13] = (byte) geom.sectorsPerCluster;
        bb.putShort(14, (short) RESERVED_SECTORS);
        sec[16] = (byte) NUM_FATS;
        bb.putShort(17, (short) 0);
        bb.putShort(19, (short) 0);
        sec[21] = (byte) 0xF8;
        bb.putShort(22, (short) 0);
        bb.putShort(24, (short) 63);
        bb.putShort(26, (short) 255);
        bb.putInt(28, (int) PART_LBA_START);
        bb.putInt(32, (int) geom.partSectors);
        bb.putInt(36, (int) geom.fatSectors);
        bb.putShort(40, (short) 0);
        bb.putShort(42, (short) 0);
        bb.putInt(44, ROOT_CLUSTER);
        bb.putShort(48, (short) 1);
        bb.putShort(50, (short) 6);
        sec[64] = (byte) 0x80;
        sec[66] = 0x29;
        bb.putInt(67, volId);
        System.arraycopy(label11, 0, sec, 71, 11);
        System.arraycopy("FAT32   ".getBytes(US_ASCII), 0, sec, 82, 8);
        sec[510] = 0x55;
        sec[511] = (byte) 0xAA;
        return sec;
    }

    private static byte[] buildFsInfo(long freeClusters, long nextFree) {
        byte[] sec = new byte[SECTOR_SIZE];
        ByteBuffer bb = ByteBuffer.wrap(sec).order(ByteOrder.LITTLE_ENDIAN);
        bb.putInt(0, 0x41615252);
        bb.putInt(484, 0x61417272);
        bb.putInt(488, (int) freeClusters);
        bb.putInt(492, (int) nextFree);
        bb.putInt(508, 0xAA550000);
        return sec;
    }

    private static byte[] formatVolumeLabel(String raw) {
        StringBuilder sb = new StringBuilder(11);
        String upper = (raw == null ? "" : raw).toUpperCase(Locale.ROOT);
        for (int i = 0; i < upper.length() && sb.length() < 11; i++) {
            char ch = upper.charAt(i);
            if ((ch >= 'A' && ch <= 'Z') || (ch >= '0' && ch <= '9') || ch == ' ' || ch == '_' || ch == '-') {
                sb.append(ch);
            }
        }
        String label = sb.length() == 0 ? "SC6531SD" : sb.toString();
        while (label.length() < 11) label += " ";
        return label.getBytes(US_ASCII);
    }

    private static byte[] buildShortEntry(byte[] short11, int attr, int firstCluster, long fileSize, int dosDate, int dosTime) {
        byte[] entry = new byte[32];
        ByteBuffer bb = ByteBuffer.wrap(entry).order(ByteOrder.LITTLE_ENDIAN);
        System.arraycopy(short11, 0, entry, 0, 11);
        entry[11] = (byte) attr;
        bb.putShort(14, (short) dosTime);
        bb.putShort(16, (short) dosDate);
        bb.putShort(18, (short) dosDate);
        bb.putShort(20, (short) ((firstCluster >>> 16) & 0xFFFF));
        bb.putShort(22, (short) dosTime);
        bb.putShort(24, (short) dosDate);
        bb.putShort(26, (short) (firstCluster & 0xFFFF));
        bb.putInt(28, (int) (fileSize & 0xFFFFFFFFL));
        return entry;
    }

    private static int lfnChecksum(byte[] short11) {
        int sum = 0;
        for (int i = 0; i < 11; i++) {
            sum = (((sum & 1) << 7) + (sum >>> 1) + (short11[i] & 0xFF)) & 0xFF;
        }
        return sum;
    }

    private static List<byte[]> buildLfnEntries(String longName, byte[] short11) {
        int checksum = lfnChecksum(short11);
        List<Integer> utf16 = new ArrayList<Integer>(longName.length() + 13);
        for (int i = 0; i < longName.length(); i++) {
            utf16.add((int) longName.charAt(i));
        }
        if (utf16.size() % 13 != 0) {
            utf16.add(0);
            while (utf16.size() % 13 != 0) {
                utf16.add(0xFFFF);
            }
        }
        int numEntries = utf16.size() / 13;
        int[] offsets = new int[] { 1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30 };
        List<byte[]> out = new ArrayList<byte[]>(numEntries);
        for (int seq = numEntries; seq >= 1; seq--) {
            byte[] e = new byte[32];
            ByteBuffer bb = ByteBuffer.wrap(e).order(ByteOrder.LITTLE_ENDIAN);
            e[0] = (byte) (seq | (seq == numEntries ? 0x40 : 0));
            e[11] = (byte) ATTR_LFN;
            e[12] = 0;
            e[13] = (byte) checksum;
            bb.putShort(26, (short) 0);
            int base = (seq - 1) * 13;
            for (int k = 0; k < 13; k++) {
                bb.putShort(offsets[k], utf16.get(base + k).shortValue());
            }
            out.add(e);
        }
        return out;
    }

    private static boolean isShortChar(char c) {
        return (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || "$%'-_@~`!(){}^#&".indexOf(c) >= 0;
    }

    private static String sanitizeShortPart(String part, int maxLen) {
        String upper = part.toUpperCase(Locale.ROOT);
        StringBuilder sb = new StringBuilder(maxLen);
        for (int i = 0; i < upper.length() && sb.length() < maxLen; i++) {
            char ch = upper.charAt(i);
            if (ch == ' ' || ch == '.') continue;
            sb.append(isShortChar(ch) ? ch : '_');
        }
        return sb.toString();
    }

    private static boolean needsLongName(String original, byte[] short11) {
        String base = new String(short11, 0, 8, US_ASCII).trim();
        String ext = new String(short11, 8, 3, US_ASCII).trim();
        String recon = ext.isEmpty() ? base : (base + "." + ext);
        return !recon.equals(original);
    }

    private static byte[] makeUniqueShortName(String name, Set<String> used) throws IOException {
        int dot = name.lastIndexOf('.');
        String rawBase = dot > 0 ? name.substring(0, dot) : name;
        String rawExt = dot > 0 ? name.substring(dot + 1) : "";
        String cleanBase = sanitizeShortPart(rawBase, 8);
        if (cleanBase.isEmpty()) cleanBase = "FILE";
        String cleanExt = sanitizeShortPart(rawExt, 3);

        boolean exactFit = rawBase.toUpperCase(Locale.ROOT).equals(cleanBase)
                && rawExt.toUpperCase(Locale.ROOT).equals(cleanExt)
                && rawBase.length() <= 8 && rawExt.length() <= 3
                && rawBase.indexOf(' ') < 0 && rawExt.indexOf(' ') < 0;

        String first = padRight(cleanBase, 8) + padRight(cleanExt, 3);
        if (exactFit && used.add(first)) {
            return first.getBytes(US_ASCII);
        }
        for (int n = 1; n < 999999; n++) {
            String tail = "~" + n;
            int maxStem = Math.max(1, 8 - tail.length());
            String stem = cleanBase.length() > maxStem ? cleanBase.substring(0, maxStem) : cleanBase;
            String cand = padRight(stem + tail, 8) + padRight(cleanExt, 3);
            if (used.add(cand)) {
                return cand.getBytes(US_ASCII);
            }
        }
        throw new IOException("Cannot allocate unique 8.3 name for " + name);
    }

    private static String padRight(String s, int len) {
        StringBuilder sb = new StringBuilder(s);
        while (sb.length() < len) sb.append(' ');
        return sb.toString();
    }

    private static int packDosDate(Calendar cal) {
        int year = Math.max(0, Math.min(127, cal.get(Calendar.YEAR) - 1980));
        int month = Math.max(1, Math.min(12, cal.get(Calendar.MONTH) + 1));
        int day = Math.max(1, Math.min(31, cal.get(Calendar.DAY_OF_MONTH)));
        return (year << 9) | (month << 5) | day;
    }

    private static int packDosTime(Calendar cal) {
        int hour = Math.max(0, Math.min(23, cal.get(Calendar.HOUR_OF_DAY)));
        int minute = Math.max(0, Math.min(59, cal.get(Calendar.MINUTE)));
        int second = Math.max(0, Math.min(29, cal.get(Calendar.SECOND) / 2));
        return (hour << 11) | (minute << 5) | second;
    }

    /* ---------------------------------------------------------------------- */
    /* Read / Unpack existing MBR-partitioned or superfloppy FAT32 images     */
    /* ---------------------------------------------------------------------- */

    static final class UnpackedImage {
        final int sizeMiB;
        final String volumeLabel;
        final boolean isMbr;
        final List<StagedEntry> entries;
        final File extractDir;

        UnpackedImage(int sizeMiB, String volumeLabel, boolean isMbr, List<StagedEntry> entries, File extractDir) {
            this.sizeMiB = sizeMiB;
            this.volumeLabel = volumeLabel;
            this.isMbr = isMbr;
            this.entries = entries;
            this.extractDir = extractDir;
        }
    }

    static void deleteRecursive(File target) {
        if (target == null || !target.exists()) return;
        if (target.isDirectory()) {
            File[] children = target.listFiles();
            if (children != null) {
                for (File c : children) deleteRecursive(c);
            }
        }
        target.delete();
    }

    static UnpackedImage unpackImage(File imageFile, File extractDir, ProgressCallback progress) throws IOException {
        if (imageFile == null || !imageFile.isFile()) {
            throw new IOException("Image file not found");
        }
        deleteRecursive(extractDir);
        extractDir.mkdirs();

        long fileLen = imageFile.length();
        int sizeMiB = (int) Math.max(32L, Math.min(2048L, (fileLen + (1024L * 1024L - 1L)) / (1024L * 1024L)));

        RandomAccessFile raf = new RandomAccessFile(imageFile, "r");
        try {
            byte[] sec0 = new byte[SECTOR_SIZE];
            raf.seek(0L);
            raf.readFully(sec0);
            ByteBuffer bb0 = ByteBuffer.wrap(sec0).order(ByteOrder.LITTLE_ENDIAN);

            long partLba = 0L;
            boolean isMbr = false;
            int sig = bb0.getShort(510) & 0xFFFF;
            if (sig == 0xAA55) {
                for (int i = 0; i < 4; i++) {
                    int off = 446 + i * 16;
                    int partType = sec0[off + 4] & 0xFF;
                    long lbaStart = bb0.getInt(off + 8) & 0xFFFFFFFFL;
                    long lbaCount = bb0.getInt(off + 12) & 0xFFFFFFFFL;
                    if ((partType == 0x0B || partType == 0x0C) && lbaStart > 0L && lbaCount > 0L) {
                        partLba = lbaStart;
                        isMbr = true;
                        break;
                    }
                }
            }

            byte[] bpb;
            if (isMbr) {
                bpb = new byte[SECTOR_SIZE];
                raf.seek(partLba * SECTOR_SIZE);
                raf.readFully(bpb);
            } else {
                bpb = sec0;
            }
            ByteBuffer bpbBb = ByteBuffer.wrap(bpb).order(ByteOrder.LITTLE_ENDIAN);
            int bytesPerSec = bpbBb.getShort(11) & 0xFFFF;
            int secPerClus = bpb[13] & 0xFF;
            int rsvdSecCnt = bpbBb.getShort(14) & 0xFFFF;
            int numFATs = bpb[16] & 0xFF;
            int fatSz16 = bpbBb.getShort(22) & 0xFFFF;
            long fatSz32 = bpbBb.getInt(36) & 0xFFFFFFFFL;
            long rootClus = bpbBb.getInt(44) & 0xFFFFFFFFL;
            String fsType = new String(bpb, 82, 8, US_ASCII);

            if (bytesPerSec != 512 || secPerClus <= 0 || (secPerClus & (secPerClus - 1)) != 0
                    || numFATs <= 0 || fatSz16 != 0 || fatSz32 == 0L || rootClus < 2L) {
                throw new IOException("Not a valid FAT32 image (fs=" + fsType.trim() + ", bps=" + bytesPerSec + ")");
            }

            String volumeLabel = new String(bpb, 71, 11, US_ASCII).trim();
            if (volumeLabel.isEmpty()) volumeLabel = "SC6531SD";

            long fat1Offset = (partLba + rsvdSecCnt) * (long) bytesPerSec;
            long dataOffset = fat1Offset + (numFATs * fatSz32) * (long) bytesPerSec;
            int clusterBytes = secPerClus * bytesPerSec;

            List<StagedEntry> entries = new ArrayList<StagedEntry>();
            byte[] ioBuf = new byte[16 * 1024];
            byte[] fatReadBuf = new byte[4];
            int[] fileCounter = new int[] { 0 };

            if (progress != null) progress.onProgress("Reading FAT32 directory tree...", 15);
            unpackDir(raf, fileLen, fat1Offset, dataOffset, clusterBytes,
                    (int) rootClus, null, extractDir, entries, ioBuf, fatReadBuf, fileCounter, progress);
            if (progress != null) progress.onProgress("Loaded " + fileCounter[0] + " files", 100);
            return new UnpackedImage(sizeMiB, volumeLabel, isMbr, entries, extractDir);
        } finally {
            raf.close();
        }
    }

    private static int readNextCluster(RandomAccessFile raf, long fileLen, long fat1Offset, int cluster, byte[] buf4) throws IOException {
        long off = fat1Offset + ((long) cluster) * 4L;
        if (off < 0L || off + 4L > fileLen) return EOC;
        raf.seek(off);
        raf.readFully(buf4);
        return ByteBuffer.wrap(buf4).order(ByteOrder.LITTLE_ENDIAN).getInt(0) & 0x0FFFFFFF;
    }

    private static List<Integer> readClusterChain(RandomAccessFile raf, long fileLen, long fat1Offset, long dataOffset, int clusterBytes, int start, byte[] buf4) throws IOException {
        List<Integer> chain = new ArrayList<Integer>();
        Set<Integer> visited = new HashSet<Integer>();
        int cur = start & 0x0FFFFFFF;
        while (cur >= 2 && cur <= 0x0FFFFFF7 && visited.add(cur)) {
            long cOff = dataOffset + ((long) cur - 2L) * (long) clusterBytes;
            if (cOff < 0L || cOff + clusterBytes > fileLen) break;
            chain.add(cur);
            cur = readNextCluster(raf, fileLen, fat1Offset, cur, buf4);
        }
        return chain;
    }

    private static void unpackDir(
            RandomAccessFile raf,
            long fileLen,
            long fat1Offset,
            long dataOffset,
            int clusterBytes,
            int dirCluster,
            String parentId,
            File hostDir,
            List<StagedEntry> entries,
            byte[] ioBuf,
            byte[] fatReadBuf,
            int[] fileCounter,
            ProgressCallback progress
    ) throws IOException {
        List<Integer> chain = readClusterChain(raf, fileLen, fat1Offset, dataOffset, clusterBytes, dirCluster, fatReadBuf);
        List<Integer> lfnSeqs = new ArrayList<Integer>();
        List<String> lfnChunks = new ArrayList<String>();
        int lfnExpected = -1;
        byte[] entryBuf = new byte[32];
        byte[] cBuf = new byte[clusterBytes];

        for (int cluster : chain) {
            raf.seek(dataOffset + ((long) cluster - 2L) * (long) clusterBytes);
            raf.readFully(cBuf);

            for (int off = 0; off + 32 <= clusterBytes; off += 32) {
                System.arraycopy(cBuf, off, entryBuf, 0, 32);
                int first = entryBuf[0] & 0xFF;
                if (first == 0x00) return;
                if (first == 0xE5) {
                    lfnSeqs.clear();
                    lfnChunks.clear();
                    lfnExpected = -1;
                    continue;
                }

                int attr = entryBuf[11] & 0xFF;
                if (attr == ATTR_LFN) {
                    int seq = first & 0x3F;
                    boolean isStart = (first & 0x40) != 0;
                    int csum = entryBuf[13] & 0xFF;
                    if (isStart) {
                        lfnSeqs.clear();
                        lfnChunks.clear();
                        lfnExpected = csum;
                    } else if (csum != lfnExpected) {
                        lfnSeqs.clear();
                        lfnChunks.clear();
                        lfnExpected = -1;
                        continue;
                    }
                    if (seq > 0) {
                        lfnSeqs.add(seq);
                        lfnChunks.add(decodeLfnChunk(entryBuf));
                    }
                    continue;
                }

                if ((attr & 0x08) != 0) {
                    lfnSeqs.clear();
                    lfnChunks.clear();
                    lfnExpected = -1;
                    continue;
                }

                byte[] short11 = new byte[11];
                System.arraycopy(entryBuf, 0, short11, 0, 11);
                String name;
                if (!lfnSeqs.isEmpty() && lfnExpected == lfnChecksum(short11)) {
                    StringBuilder full = new StringBuilder();
                    for (int s = 1; s <= lfnSeqs.size() + 2; s++) {
                        int idx = lfnSeqs.indexOf(s);
                        if (idx >= 0) full.append(lfnChunks.get(idx));
                    }
                    String assembled = full.toString();
                    name = assembled.isEmpty() ? decodeShortName(short11, entryBuf[12] & 0xFF) : assembled;
                } else {
                    name = decodeShortName(short11, entryBuf[12] & 0xFF);
                }
                lfnSeqs.clear();
                lfnChunks.clear();
                lfnExpected = -1;

                if (".".equals(name) || "..".equals(name) || name.isEmpty()) continue;

                ByteBuffer eBb = ByteBuffer.wrap(entryBuf).order(ByteOrder.LITTLE_ENDIAN);
                int clusHi = eBb.getShort(20) & 0xFFFF;
                int clusLo = eBb.getShort(26) & 0xFFFF;
                int firstClus = (clusHi << 16) | clusLo;
                long fSize = eBb.getInt(28) & 0xFFFFFFFFL;

                String safeName = name.replaceAll("[\\\\/:*?\"<>|]", "_");
                if ((attr & ATTR_DIRECTORY) != 0) {
                    File subHost = new File(hostDir, safeName + "_" + entries.size());
                    subHost.mkdirs();
                    StagedEntry dirEntry = new StagedEntry(name, true, parentId, null, 0L);
                    entries.add(dirEntry);
                    if (firstClus >= 2) {
                        unpackDir(raf, fileLen, fat1Offset, dataOffset, clusterBytes,
                                firstClus, dirEntry.id, subHost, entries, ioBuf, fatReadBuf, fileCounter, progress);
                    }
                } else {
                    File outHost = new File(hostDir, entries.size() + "_" + safeName);
                    File p = outHost.getParentFile();
                    if (p != null && !p.exists()) p.mkdirs();
                    long remaining = fSize;
                    java.io.FileOutputStream fos = new java.io.FileOutputStream(outHost);
                    try {
                        if (firstClus >= 2 && remaining > 0L) {
                            List<Integer> fChain = readClusterChain(raf, fileLen, fat1Offset, dataOffset, clusterBytes, firstClus, fatReadBuf);
                            for (int fc : fChain) {
                                if (remaining <= 0L) break;
                                raf.seek(dataOffset + ((long) fc - 2L) * (long) clusterBytes);
                                int leftInClus = (int) Math.min(remaining, (long) clusterBytes);
                                while (leftInClus > 0) {
                                    int chunk = Math.min(leftInClus, ioBuf.length);
                                    int r = raf.read(ioBuf, 0, chunk);
                                    if (r <= 0) break;
                                    fos.write(ioBuf, 0, r);
                                    leftInClus -= r;
                                    remaining -= r;
                                }
                            }
                        }
                    } finally {
                        fos.close();
                    }
                    entries.add(new StagedEntry(name, false, parentId, Uri.fromFile(outHost), outHost.length()));
                    fileCounter[0]++;
                    if (progress != null && (fileCounter[0] % 8 == 0)) {
                        progress.onProgress("Unpacked " + fileCounter[0] + " files...", 55);
                    }
                }
            }
        }
    }

    private static String decodeLfnChunk(byte[] entry) {
        ByteBuffer bb = ByteBuffer.wrap(entry).order(ByteOrder.LITTLE_ENDIAN);
        int[] offsets = new int[] { 1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30 };
        StringBuilder sb = new StringBuilder(13);
        for (int o : offsets) {
            int ch = bb.getShort(o) & 0xFFFF;
            if (ch == 0x0000 || ch == 0xFFFF) break;
            sb.append((char) ch);
        }
        return sb.toString();
    }

    private static String decodeShortName(byte[] short11, int ntRes) {
        String base = new String(short11, 0, 8, US_ASCII).replaceFirst(" +$", "");
        String ext = new String(short11, 8, 3, US_ASCII).replaceFirst(" +$", "");
        if ((ntRes & 0x08) != 0) base = base.toLowerCase(Locale.ROOT);
        if ((ntRes & 0x10) != 0) ext = ext.toLowerCase(Locale.ROOT);
        return ext.isEmpty() ? base : (base + "." + ext);
    }
}
