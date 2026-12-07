// Spike (d) for the Wireless Monitor: does H.264 from the desktop's encoders decode on Android
// with MediaCodec in low-latency mode, and how long does each picture take?
//
// Runs with app_process, so it needs no app installed and touches nothing else on the device:
//   decode-probe.sh <file.h264> <width> <height>
// For each AVC decoder it prints whether FEATURE_LowLatency is there, then decodes the file
// paced at 60 fps onto an ImageReader surface, with KEY_LOW_LATENCY off and on, and reports
// per-picture latency (queueInputBuffer to the decoded picture) and how many pictures the
// decoder held before its first output.

import android.graphics.ImageFormat;
import android.media.Image;
import android.media.ImageReader;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaCodecList;
import android.media.MediaFormat;
import android.os.Build;
import android.os.Looper;

import java.io.ByteArrayOutputStream;
import java.io.FileInputStream;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

public final class DecodeProbe {
    private static final long FRAME_US = 16_667;

    public static void main(String[] args) throws Exception {
        Looper.prepare();
        byte[] data = read(args[0]);
        int width = Integer.parseInt(args[1]);
        int height = Integer.parseInt(args[2]);
        String only = args.length > 3 ? args[3] : null;
        List<byte[]> units = new ArrayList<>();
        byte[] config = split(data, units);
        System.out.printf("{\"file\":\"%s\",\"bytes\":%d,\"pictures\":%d,\"config_bytes\":%d,\"sdk\":%d,\"device\":\"%s\"}%n",
                args[0], data.length, units.size(), config.length, Build.VERSION.SDK_INT, Build.MODEL);
        for (MediaCodecInfo info : new MediaCodecList(MediaCodecList.REGULAR_CODECS).getCodecInfos()) {
            if (info.isEncoder() || !Arrays.asList(info.getSupportedTypes()).contains(MediaFormat.MIMETYPE_VIDEO_AVC)) continue;
            if (only != null && !info.getName().equals(only)) continue;
            MediaCodecInfo.CodecCapabilities caps = info.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC);
            boolean lowLatency = caps.isFeatureSupported(MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency);
            boolean size = caps.getVideoCapabilities().isSizeSupported(width, height);
            System.out.printf("{\"decoder\":\"%s\",\"hardware\":%b,\"software_only\":%b,\"feature_low_latency\":%b,\"size_supported\":%b,\"max\":\"%s x %s\"}%n",
                    info.getName(), info.isHardwareAccelerated(), info.isSoftwareOnly(), lowLatency, size,
                    caps.getVideoCapabilities().getSupportedWidths().getUpper(), caps.getVideoCapabilities().getSupportedHeights().getUpper());
            if (!size) continue;
            for (boolean on : new boolean[] {false, true}) {
                try {
                    decode(info.getName(), config, units, width, height, on);
                } catch (Exception e) {
                    System.out.printf("{\"decoder\":\"%s\",\"low_latency\":%b,\"error\":\"%s\"}%n", info.getName(), on, e);
                }
            }
        }
    }

    private static void decode(String name, byte[] config, List<byte[]> units, int width, int height, boolean lowLatency) throws Exception {
        ImageReader reader = ImageReader.newInstance(width, height, ImageFormat.YUV_420_888, 4);
        MediaCodec codec = MediaCodec.createByCodecName(name);
        MediaFormat format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height);
        if (lowLatency) format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1);
        format.setInteger(MediaFormat.KEY_PRIORITY, 0);
        codec.configure(format, reader.getSurface(), null, 0);
        codec.start();
        MediaCodec.BufferInfo out = new MediaCodec.BufferInfo();
        long[] queued = new long[units.size()];
        long[] latency = new long[units.size()];
        Arrays.fill(latency, -1);
        int firstOutputAfter = -1, decoded = 0;
        // SPS/PPS first, flagged as config, as the link's CONFIG packet will be.
        int in = codec.dequeueInputBuffer(1_000_000);
        codec.getInputBuffer(in).put(config);
        codec.queueInputBuffer(in, 0, config.length, 0, MediaCodec.BUFFER_FLAG_CODEC_CONFIG);
        long start = System.nanoTime();
        for (int i = 0; i < units.size() || decoded < units.size(); ) {
            long due = start + i * FRAME_US * 1000;
            if (i < units.size() && System.nanoTime() >= due) {
                in = codec.dequeueInputBuffer(0);
                if (in >= 0) {
                    ByteBuffer buffer = codec.getInputBuffer(in);
                    buffer.put(units.get(i));
                    queued[i] = System.nanoTime();
                    codec.queueInputBuffer(in, 0, units.get(i).length, i * FRAME_US, i == 0 ? MediaCodec.BUFFER_FLAG_KEY_FRAME : 0);
                    i++;
                }
            }
            int index = codec.dequeueOutputBuffer(out, 1000);
            if (index >= 0) {
                int picture = (int) (out.presentationTimeUs / FRAME_US);
                if (picture < latency.length && latency[picture] < 0) {
                    latency[picture] = System.nanoTime() - queued[picture];
                    if (firstOutputAfter < 0) firstOutputAfter = i;
                    decoded++;
                }
                codec.releaseOutputBuffer(index, true);
                Image image = reader.acquireLatestImage();
                if (image != null) image.close();
            } else if (i >= units.size() && System.nanoTime() - start > (units.size() + 120) * FRAME_US * 1000) {
                break; // pictures the decoder never gave back
            }
        }
        codec.stop();
        codec.release();
        reader.close();
        long[] ok = Arrays.stream(latency).filter(l -> l >= 0).sorted().toArray();
        double median = ok.length > 0 ? ok[ok.length / 2] / 1e6 : -1;
        double p95 = ok.length > 0 ? ok[(int) Math.min(ok.length - 1, Math.round(ok.length * 0.95))] / 1e6 : -1;
        double max = ok.length > 0 ? ok[ok.length - 1] / 1e6 : -1;
        System.out.printf("{\"decoder\":\"%s\",\"low_latency\":%b,\"decoded\":%d,\"of\":%d,\"held_before_first_output\":%d,"
                        + "\"latency_ms\":{\"median\":%.2f,\"p95\":%.2f,\"max\":%.2f}}%n",
                name, lowLatency, decoded, units.size(), firstOutputAfter, median, p95, max);
    }

    private static byte[] read(String path) throws Exception {
        try (FileInputStream in = new FileInputStream(path)) {
            ByteArrayOutputStream all = new ByteArrayOutputStream();
            byte[] chunk = new byte[1 << 16];
            for (int n; (n = in.read(chunk)) > 0; ) all.write(chunk, 0, n);
            return all.toByteArray();
        }
    }

    /** Splits Annex B into the first SPS/PPS and one unit per picture (a slice with first_mb 0 starts one). */
    private static byte[] split(byte[] data, List<byte[]> units) {
        List<int[]> nals = new ArrayList<>();
        for (int i = 0; i + 3 < data.length; i++) {
            if (data[i] == 0 && data[i + 1] == 0 && (data[i + 2] == 1 || (data[i + 2] == 0 && data[i + 3] == 1))) {
                int header = data[i + 2] == 1 ? i + 3 : i + 4;
                nals.add(new int[] {i, header});
                i = header;
            }
        }
        ByteArrayOutputStream config = new ByteArrayOutputStream();
        boolean configDone = false, unitHasSlice = false;
        int unitStart = -1;
        for (int n = 0; n < nals.size(); n++) {
            int at = nals.get(n)[0], header = nals.get(n)[1];
            int end = n + 1 < nals.size() ? nals.get(n + 1)[0] : data.length;
            int type = data[header] & 0x1f;
            if (!configDone && (type == 7 || type == 8)) {
                config.write(data, at, end - at);
                configDone = type == 8;
                continue;
            }
            boolean slice = type == 1 || type == 5;
            // first_mb_in_slice is ue(v): 0 is a single 1 bit, so a picture's first slice starts with it.
            boolean firstSlice = slice && header + 1 < data.length && (data[header + 1] & 0x80) != 0;
            if ((type == 9 || type == 7 || firstSlice) && unitHasSlice) {
                units.add(Arrays.copyOfRange(data, unitStart, at));
                unitStart = -1;
                unitHasSlice = false;
            }
            if (unitStart < 0) unitStart = at;
            unitHasSlice |= slice;
        }
        if (unitHasSlice) units.add(Arrays.copyOfRange(data, unitStart, data.length));
        return config.toByteArray();
    }

}
