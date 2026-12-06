package app.astral.android

object Native {
    @JvmStatic external fun assetImage(name: String?, pixels: Int, dark: Boolean): ByteArray?
    @JvmStatic external fun attachBridge(bridgeClass: Class<*>?)
    @JvmStatic external fun cachedImage(url: String?): ByteArray?
    @JvmStatic external fun composerStyles(value: String?): String?
    @JvmStatic external fun cutoutShape(x: Double, y: Double, width: Double, height: Double): DoubleArray?
    @JvmStatic external fun emitEvent(event: String?)
    @JvmStatic external fun emojiURL(codepoints: String?): String?
    @JvmStatic external fun eval(identifier: String?, code: String?): String?
    @JvmStatic external fun extractResources(moduleApk: String?, dataDirectory: String?): String?
    @JvmStatic external fun fetchHttps(url: String?, limit: Int): ByteArray?
    @JvmStatic external fun iconPath(name: String?): String?
    @JvmStatic external fun initialize(names: Array<String>?, dataDirectory: String?, resourceDirectory: String?, languages: Array<String>?, discordVersion: String?, environment: String?): Int
    @JvmStatic external fun installGuestHost()
    @JvmStatic external fun installNetwork(sourceDirectory: String?, dataDirectory: String?)
    @JvmStatic external fun installResourceImages(sourceDirectory: String?, packageName: String?)
    @JvmStatic external fun installStartupHooks(dataDirectory: String?, propertyNames: Array<String>?)
    @JvmStatic external fun invokeHandler(handle: Long, proxy: Any?, method: Any?, arguments: Any?): Any?
    @JvmStatic external fun invokeNamed(handle: Long, receiver: Any?, method: String?, arguments: Any?): Any?
    @JvmStatic external fun isOwnAsset(name: String?): Boolean
    @JvmStatic external fun keepPhoenix(dataDirectory: String?)
    @JvmStatic external fun mainActivity(): Any?
    @JvmStatic external fun openPhoenixGate(nativeDirectory: String?, apks: Array<String>?)
    @JvmStatic external fun plugins(): String?
    @JvmStatic external fun prepare(module: Any?, loader: Any?, handler: Class<*>?)
    @JvmStatic external fun propertyNames(dataDirectory: String?, sourceDirectory: String?): Array<String>?
    @JvmStatic external fun refreshDecorations()
    @JvmStatic external fun releaseHandler(handle: Long)
    @JvmStatic external fun renderSvg(svg: ByteArray?, width: Int, height: Int): ByteArray?
    @JvmStatic external fun resolveHostNames(dataDirectory: String?, sourceDirectory: String?)
    @JvmStatic external fun setEnabled(identifier: String?, enabled: Boolean)
    @JvmStatic external fun sheetEvent(sheet: Long, action: String?, value: String?, closed: Boolean)
}
