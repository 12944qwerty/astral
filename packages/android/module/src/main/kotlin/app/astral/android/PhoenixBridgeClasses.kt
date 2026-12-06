package app.astral.android

object PhoenixBridgeClasses {
    fun mainActivity(loader: ClassLoader): Class<*> =
        try {
            loader.loadClass("com.discord.nativeapp.MainActivity")
        } catch (_: ClassNotFoundException) {
            loader.loadClass("com.discord.main.MainActivity")
        }

    fun isMainActivity(activity: android.app.Activity): Boolean =
        activity.javaClass.name in setOf("com.discord.main.MainActivity", "com.discord.nativeapp.MainActivity")

    fun resolve(loader: ClassLoader, name: String, initialize: Boolean = false): Class<*> {
        for (prefix in listOf("com.discord.nativeapp.leyline.bridge", "com.discord.nativeapp.bridge")) {
            try {
                return Class.forName("$prefix.$name", initialize, loader)
            } catch (_: ClassNotFoundException) {
            }
        }
        throw ClassNotFoundException("Phoenix bridge class $name was not found")
    }
}
