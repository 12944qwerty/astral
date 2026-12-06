package app.astral.android;

import android.content.pm.ApplicationInfo;
import android.os.Build;
import android.os.Process;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

final class NativeLibrary {
    private static final String NAME = "libastral.so";

    private NativeLibrary() {}

    static void load(ApplicationInfo module, ApplicationInfo app) throws IOException {
        System.load(path(module, app));
    }

    private static String path(ApplicationInfo module, ApplicationInfo app) throws IOException {
        if (module.nativeLibraryDir != null) {
            File installed = new File(module.nativeLibraryDir, NAME);
            if (installed.isFile()) return installed.getAbsolutePath();
        }
        File apk = new File(module.sourceDir);
        File folder = new File(app.dataDir, "code_cache/astral/" + apk.lastModified() + "-" + apk.length());
        File target = new File(folder, NAME);
        if (target.isFile()) return target.getAbsolutePath();
        deleteRecursively(folder.getParentFile());
        if (!folder.mkdirs() && !folder.isDirectory()) throw new IOException("Failed to create " + folder);
        extract(apk, target);
        return target.getAbsolutePath();
    }

    private static void extract(File apk, File target) throws IOException {
        try (ZipFile zip = new ZipFile(apk)) {
            ZipEntry entry = null;
            for (String abi : Build.SUPPORTED_ABIS) {
                entry = zip.getEntry("lib/" + abi + "/" + NAME);
                if (entry != null) break;
            }
            if (entry == null) throw new IOException("astral's APK has no " + NAME + " for this device");
            File staging = new File(target.getParentFile(), NAME + "." + Process.myPid() + ".partial");
            try (InputStream input = zip.getInputStream(entry); FileOutputStream output = new FileOutputStream(staging)) {
                byte[] buffer = new byte[65536];
                for (int read; (read = input.read(buffer)) > 0; ) output.write(buffer, 0, read);
                output.getFD().sync();
            }
            if (entry.getSize() >= 0 && staging.length() != entry.getSize()) {
                throw new IOException("Extracted " + NAME + " is " + staging.length() + " bytes, expected " + entry.getSize());
            }
            if (!staging.renameTo(target)) {
                staging.delete();
                if (!target.isFile()) throw new IOException("Failed to move the extracted " + NAME + " into place");
            }
        }
    }

    private static void deleteRecursively(File file) {
        if (file == null) return;
        File[] children = file.listFiles();
        if (children != null) for (File child : children) deleteRecursively(child);
        file.delete();
    }
}
