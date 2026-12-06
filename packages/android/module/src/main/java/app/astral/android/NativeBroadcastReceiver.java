package app.astral.android;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

final class NativeBroadcastReceiver extends BroadcastReceiver {
    private final long handle;

    NativeBroadcastReceiver(long handle) {
        this.handle = handle;
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        Native.invokeNamed(handle, this, "onReceive", new Object[] {context, intent});
    }

    @Override
    protected void finalize() {
        Native.releaseHandler(handle);
    }
}
