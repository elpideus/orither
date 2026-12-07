// The app's own MonitorDecoder on a live, paced stream from the computer, without pairing:
// `loopback --serve 27183` in the nested session, `adb reverse tcp:27183 tcp:27183`, and
// this with app_process and the installed app's classes:
//   CLASSPATH=$(pm path dev.orither | cut -d: -f2):/data/local/tmp/monitor-probe.dex \
//     app_process / MonitorProbe 27183 1920 1200 20
// It counts the pictures that reach the surface each second and how far apart they come.

import android.graphics.ImageFormat;
import android.media.Image;
import android.media.ImageReader;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;

import java.net.Socket;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

import dev.orither.feature.monitor.MonitorDecoder;
import kotlin.Unit;

public final class MonitorProbe {
    public static void main(String[] args) throws Exception {
        // As in an app: MediaCodec made on a thread without a looper falls back to the main one.
        Looper.prepareMainLooper();
        int port = Integer.parseInt(args[0]), width = Integer.parseInt(args[1]), height = Integer.parseInt(args[2]);
        int seconds = Integer.parseInt(args[3]);
        HandlerThread images = new HandlerThread("images");
        images.start();
        ImageReader reader = ImageReader.newInstance(width, height, ImageFormat.YUV_420_888, 4);
        List<Long> shown = Collections.synchronizedList(new ArrayList<>());
        reader.setOnImageAvailableListener(r -> {
            Image image = r.acquireLatestImage();
            if (image != null) {
                shown.add(System.nanoTime());
                image.close();
            }
        }, new Handler(images.getLooper()));
        Socket socket = new Socket("127.0.0.1", port);
        socket.setTcpNoDelay(true);
        MonitorDecoder decoder = new MonitorDecoder(reader.getSurface(), socket.getInputStream(), (w, h) -> {
            System.out.printf("{\"session\":\"%dx%d\"}%n", w, h);
            return Unit.INSTANCE;
        });
        Thread decoding = new Thread(decoder::run, "monitor video");
        decoding.start();
        long start = System.nanoTime();
        for (int second = 1; second <= seconds && decoding.isAlive(); second++) {
            Thread.sleep(1000);
            long now = System.nanoTime();
            List<Long> last;
            synchronized (shown) {
                last = new ArrayList<>();
                for (long at : shown) if (now - at < 1_000_000_000L) last.add(at);
            }
            long gap = 0;
            for (int i = 1; i < last.size(); i++) gap = Math.max(gap, last.get(i) - last.get(i - 1));
            System.out.printf("{\"second\":%d,\"shown\":%d,\"longest_gap_ms\":%.1f}%n", second, last.size(), gap / 1e6);
        }
        System.out.printf("{\"total_shown\":%d,\"over_s\":%.1f}%n", shown.size(), (System.nanoTime() - start) / 1e9);
        decoder.stop();
        socket.close();
        // Used to the end, or the collector takes it and abandons the decoder's surface.
        reader.close();
        System.exit(0);
    }
}
