package app.astral.android;

import android.app.Application;
import android.util.Log;
import io.github.libxposed.api.XposedModule;
import io.github.libxposed.api.XposedModuleInterface.PackageReadyParam;

public final class Astral extends XposedModule {
    private static final String DISCORD_PACKAGE = "com.discord";

    @Override
    public void onPackageReady(PackageReadyParam param) {
        if (!param.isFirstPackage() || !DISCORD_PACKAGE.equals(param.getPackageName())) return;
        if (!DISCORD_PACKAGE.equals(Application.getProcessName())) return;
        try {
            NativeLibrary.load(getModuleApplicationInfo(), param.getApplicationInfo());
            Native.start(this, param, NativeHandler.class);
        } catch (Throwable error) {
            Log.e("astral", "Failed to start astral", error);
        }
    }
}
