package app.astral.android

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.widget.Toast
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import io.github.libxposed.api.XposedInterface.ExceptionMode
import io.github.libxposed.api.XposedModule
import java.lang.reflect.Method
import java.lang.reflect.Proxy
import java.lang.ref.WeakReference
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean

object PhoenixBridge {
    @Volatile var capturing = false
    private const val RETRY_INTERVAL_MS = 1000L
    private const val TWEEN_FRAME_MS = 16L
    private val tweening = java.util.concurrent.atomic.AtomicBoolean(false)

    private const val GUEST_EVENT_PASS = 0
    private const val GUEST_EVENT_CLOSE_MENU = 2
    private const val FUNCTION0 = "kotlin.jvm.functions.Function0"
    private const val EXPORT_BACKUP_REQUEST = 0xA571
    private const val IMPORT_BACKUP_REQUEST = 0xA572
    private const val SYNC_FOLDER_REQUEST = 0xA573
    private const val PICK_FILE_REQUEST = 0xA574
    private const val MAXIMUM_BACKUP_BYTES = 1 shl 20

    @Volatile private var guestHost: Any? = null
    @Volatile private var hostInvoke: Method? = null
    private var applyOps: Method? = null
    private val delivering = ThreadLocal.withInitial { false }
    private val worker = HandlerThread("astral-wire").apply { start() }
    private val handler = Handler(worker.looper)
    private val mainHandler = Handler(Looper.getMainLooper())
    private const val PERMILLE = 1000f
    private data class PendingWebAuth(val activity: WeakReference<Activity>, val finish: (String?, String?, String?) -> Unit)
    @Volatile private var currentActivity: WeakReference<Activity>? = null
    @Volatile private var pendingExport: String? = null
    @Volatile private var pendingFilePick: Long? = null
    private val pendingWebAuth = ConcurrentHashMap<Long, PendingWebAuth>()

    fun install(module: XposedModule, loader: ClassLoader) {
        val type = PhoenixBridgeClasses.resolve(loader, "GuestHost")
        val method = type.getDeclaredMethod("applyOps", ByteArray::class.java, Int::class.javaPrimitiveType)
        method.isAccessible = true
        applyOps = method
        module.hook(method)
            .setExceptionMode(ExceptionMode.PROTECTIVE)
            .intercept { chain ->
                guestHost = chain.thisObject
                if (delivering.get() == true) {
                    if (capturing) Native.captureBatch(chain.getArg(0) as ByteArray, chain.getArg(1) as Int)
                    return@intercept chain.proceed()
                }
                val ops = chain.getArg(0) as ByteArray
                val length = chain.getArg(1) as Int
                if (capturing) Native.captureBatch(ops, length)
                val rewritten = Native.rewrite(ops, length)
                Native.refreshBack()
                if (capturing && rewritten != null) Native.captureBatch(rewritten, rewritten.size)
                val result = if (rewritten == null) chain.proceed() else chain.proceed(arrayOf<Any>(rewritten, rewritten.size))
                scheduleTween()
                result
            }
        hookHostCalls(module, type)
        hookEvents(module, type, loader)
        installBackupActions(module, loader)
        handler.postDelayed(::retry, RETRY_INTERVAL_MS)
        Log.info("Hooked GuestHost.applyOps")
    }

    private val resending = ThreadLocal.withInitial { false }
    private val requests = java.util.concurrent.Executors.newCachedThreadPool()

    private fun resendRequest(host: Any?, invoke: Method, frame: ByteArray) {
        val outgoing = runCatching { Native.interceptHostRequest(frame) }
            .onFailure { Log.error("Failed to run plugins on a Discord request", it) }
            .getOrNull() ?: frame
        resending.set(true)
        try {
            invoke.invoke(host, outgoing)
        } catch (error: Throwable) {
            Log.error("Failed to send a Discord request after plugins ran", error)
        } finally {
            resending.set(false)
        }
    }

    private fun hookHostCalls(module: XposedModule, type: Class<*>) {
        val invoke = runCatching { type.getDeclaredMethod("invoke", ByteArray::class.java) }.getOrNull()
            ?: return Log.warning("GuestHost has no invoke method; host calls are not rewritten")
        invoke.isAccessible = true
        hostInvoke = invoke
        module.hook(invoke)
            .setExceptionMode(ExceptionMode.PROTECTIVE)
            .intercept { chain ->
                val frame = chain.getArg(0) as? ByteArray
                if (frame == null || frame.size < 16 || frame[0].toInt() != 1 || resending.get() == true) return@intercept chain.proceed()
                val host = chain.thisObject
                if (runCatching { Native.hostRequestWanted(frame) }.getOrDefault(false)) {
                    requests.execute { resendRequest(host, invoke, frame) }
                    return@intercept null
                }
                if (runCatching { Native.hostCallClaimed(frame) }.getOrDefault(false)) return@intercept null
                val rewritten = Native.rewriteHostCall(frame)
                if (rewritten == null) chain.proceed() else chain.proceed(arrayOf<Any>(rewritten))
            }
        Log.info("Hooked GuestHost.invoke for host calls")
    }

    private fun hookEvents(module: XposedModule, type: Class<*>, loader: ClassLoader) {
        val function0 = loader.loadClass(FUNCTION0)
        val legacy = type.declaredMethods.singleOrNull {
            it.returnType == Void.TYPE && it.parameterTypes.contentEquals(arrayOf(ByteArray::class.java, function0))
        }
        val dispatch = type.declaredMethods.singleOrNull {
            val parameters = it.parameterTypes
            java.lang.reflect.Modifier.isStatic(it.modifiers) && it.returnType == Void.TYPE &&
                parameters.size == 5 && parameters[0] == type && parameters[1] == ByteArray::class.java &&
                parameters[2] == function0 && function0.isAssignableFrom(parameters[3]) && parameters[4] == Int::class.javaPrimitiveType
        }
        val enqueue = legacy ?: dispatch ?: return Log.warning("GuestHost has no event method; astral's settings rows stay inert")
        val staticDispatch = legacy == null
        val eventIndex = if (staticDispatch) 1 else 0
        val completionIndex = eventIndex + 1
        enqueue.isAccessible = true
        module.hook(enqueue)
            .setExceptionMode(ExceptionMode.PROTECTIVE)
            .intercept { chain ->
                val event = chain.getArg(eventIndex) as? ByteArray
                val host = if (staticDispatch) chain.getArg(0) else chain.thisObject
                event?.let(Native::composerEvent)?.let { before -> deliverEvent(host, enqueue, function0, before, staticDispatch) }
                if (event != null && handled(event)) {
                    chain.getArg(completionIndex)?.let { done -> handler.post { runCatching { done.javaClass.getMethod("invoke").invoke(done) } } }
                    null
                } else {
                    chain.proceed()
                }
            }
        Log.info("Hooked GuestHost.${enqueue.name} for events")
    }

    private fun deliverEvent(host: Any?, enqueue: Method, function0: Class<*>, event: ByteArray, staticDispatch: Boolean) {
        val done = Proxy.newProxyInstance(function0.classLoader, arrayOf(function0)) { proxy, method, arguments ->
            when (method.name) {
                "equals" -> proxy === arguments?.firstOrNull()
                "hashCode" -> System.identityHashCode(proxy)
                "toString" -> "astral.event"
                else -> Unit
            }
        }
        runCatching {
            if (staticDispatch) enqueue.invoke(null, host, event, done, null, 0) else enqueue.invoke(host, event, done)
        }.onFailure { Log.error("Failed to deliver the rewritten message text", it) }
    }

    private fun handled(event: ByteArray): Boolean {
        val outcome = runCatching { Native.guestEvent(event) }.getOrDefault(GUEST_EVENT_PASS)
        if (outcome == GUEST_EVENT_CLOSE_MENU) mainHandler.post { dismissMessageMenu() }
        return outcome != GUEST_EVENT_PASS
    }

    private fun dismissMessageMenu() {
        val activity = activeActivity() ?: return
        runCatching {
            @Suppress("DEPRECATION")
            activity.onBackPressed()
        }.onFailure { Log.error("Failed to close the message menu", it) }
    }

    private fun installBackupActions(module: XposedModule, loader: ClassLoader) {
        val mainActivity = PhoenixBridgeClasses.mainActivity(loader)
        val onResume = activityMethod(mainActivity, "onResume", emptyArray())
        if (onResume != null) {
            module.hook(onResume)
                .setExceptionMode(ExceptionMode.PROTECTIVE)
                .intercept { chain ->
                    val result = chain.proceed()
                    val activity = chain.thisObject as? Activity
                    if (activity != null && PhoenixBridgeClasses.isMainActivity(activity)) {
                        currentActivity = WeakReference(activity)
                    }
                    result
                }
        }
        val onDestroy = activityMethod(mainActivity, "onDestroy", emptyArray())
        if (onDestroy != null) {
            module.hook(onDestroy)
                .setExceptionMode(ExceptionMode.PROTECTIVE)
                .intercept { chain ->
                    val activity = chain.thisObject as? Activity
                    if (activity != null) {
                        pendingWebAuth.entries.filter { it.value.activity.get() === activity }.forEach { entry ->
                            entry.value.finish(null, null, "cancelled")
                        }
                    }
                    val result = chain.proceed()
                    if (activity != null && currentActivity?.get() === activity) currentActivity = null
                    result
                }
        }
        val resultMethod = activityMethod(
            mainActivity,
            "onActivityResult",
            arrayOf(Int::class.javaPrimitiveType!!, Int::class.javaPrimitiveType!!, Intent::class.java),
        ) ?: return Log.warning("Phoenix activity has no document result callback; backups stay unavailable")
        module.hook(resultMethod)
            .setExceptionMode(ExceptionMode.PROTECTIVE)
            .intercept { chain ->
                val request = chain.getArg(0) as? Int ?: return@intercept chain.proceed()
                if (request != EXPORT_BACKUP_REQUEST && request != IMPORT_BACKUP_REQUEST && request != PICK_FILE_REQUEST && request != SYNC_FOLDER_REQUEST) {
                    return@intercept chain.proceed()
                }
                val resultValue = chain.proceed()
                val activity = chain.thisObject as? Activity ?: return@intercept resultValue
                val result = chain.getArg(1) as? Int ?: Activity.RESULT_CANCELED
                val data = chain.getArg(2) as? Intent
                if (request == SYNC_FOLDER_REQUEST) {
                    val tree = if (result == Activity.RESULT_OK) data?.data else null
                    if (tree != null) Native.keepSyncFolder(activity, tree)
                    return@intercept resultValue
                }
                if (request == PICK_FILE_REQUEST) {
                    val requestID = pendingFilePick
                    pendingFilePick = null
                    if (requestID != null) {
                        val uri = if (result == Activity.RESULT_OK) data?.data else null
                        if (uri == null) {
                            Native.completeFilePick(requestID, null, null, "cancelled")
                        } else {
                            completeFilePick(activity, requestID, uri)
                        }
                    }
                    return@intercept resultValue
                }
                if (result == Activity.RESULT_OK) {
                    val uri = data?.data
                    if (uri == null) {
                        showBackupStatus(activity, "No document was selected")
                    } else if (request == EXPORT_BACKUP_REQUEST) {
                        saveBackup(activity, uri)
                    } else {
                        loadBackup(activity, uri)
                    }
                }
                if (request == EXPORT_BACKUP_REQUEST) pendingExport = null
                resultValue
            }
        Log.info("Hooked Phoenix document picker results")
    }

    private fun activityMethod(type: Class<*>, name: String, parameters: Array<Class<*>>): Method? {
        var current: Class<*>? = type
        while (current != null) {
            val method = runCatching { current.getDeclaredMethod(name, *parameters) }.getOrNull()
            if (method != null) return method.apply { isAccessible = true }
            current = current.superclass
        }
        return null
    }

    private fun activeActivity(): Activity? = currentActivity?.get()

    private fun startDocumentPicker(intent: Intent, request: Int) {
        mainHandler.post {
            val activity = activeActivity()
            if (activity == null) {
                Log.warning("Phoenix is not visible; the document picker could not open")
                return@post
            }
            runCatching { activity.startActivityForResult(intent, request) }
                .onFailure {
                    if (request == EXPORT_BACKUP_REQUEST) pendingExport = null
                    showBackupStatus(activity, "Could not open the document picker")
                }
        }
    }

    private fun saveBackup(activity: Activity, uri: Uri) {
        val contents = pendingExport ?: runCatching { Native.exportBackup() }.getOrNull()
        if (contents.isNullOrEmpty()) return showBackupStatus(activity, "Could not create the backup")
        runCatching {
            activity.contentResolver.openOutputStream(uri)?.bufferedWriter(Charsets.UTF_8)?.use { it.write(contents) }
                ?: throw IllegalStateException("The selected document could not be opened")
        }.onSuccess { showBackupStatus(activity, "Backup exported") }
            .onFailure { showBackupStatus(activity, "Could not write the backup") }
    }

    private fun loadBackup(activity: Activity, uri: Uri) {
        runCatching {
            val bytes = activity.contentResolver.openInputStream(uri)?.use { input -> input.readNBytes(MAXIMUM_BACKUP_BYTES + 1) }
                ?: throw IllegalStateException("The selected document could not be opened")
            if (bytes.size > MAXIMUM_BACKUP_BYTES) throw IllegalArgumentException("Backup exceeds 1 MiB")
            val failure = Native.applyBackup(bytes.toString(Charsets.UTF_8))
            if (failure != null) throw IllegalArgumentException(failure)
        }.onSuccess { showBackupStatus(activity, "Settings imported") }
            .onFailure { error -> showBackupStatus(activity, error.message ?: "Could not import the backup") }
    }

    private fun showBackupStatus(activity: Activity, message: String) {
        mainHandler.post { Toast.makeText(activity, message, Toast.LENGTH_LONG).show() }
    }

    private fun completeFilePick(activity: Activity, request: Long, uri: Uri) {
        val name = runCatching {
            activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) cursor.getString(0) else null
            }
        }.getOrNull() ?: uri.lastPathSegment?.substringAfterLast('/') ?: "file"
        val descriptor = runCatching { activity.contentResolver.openFileDescriptor(uri, "r")?.detachFd() }
            .onFailure { Log.error("Failed to open the picked file $uri", it) }
            .getOrNull() ?: -1
        Native.completeFilePickDescriptor(request, name, descriptor)
    }

    @JvmStatic
    fun openSheet(sheet: Long, spec: String) {
        val options = runCatching { org.json.JSONObject(spec) }.getOrNull()
        mainHandler.post {
            val activity = activeActivity()
            if (options == null || activity == null || activity.isFinishing || activity.isDestroyed) {
                Native.sheetEvent(sheet, "", "", true)
                return@post
            }
            PluginSheet.open(activity, sheet, options) { action, value, closed -> Native.sheetEvent(sheet, action, value, closed) }
        }
    }

    @JvmStatic
    fun updateSheet(sheet: Long, spec: String) {
        val options = runCatching { org.json.JSONObject(spec) }.getOrNull() ?: return
        mainHandler.post { PluginSheet.update(sheet, options) }
    }

    @JvmStatic
    fun closeSheet(sheet: Long) {
        mainHandler.post { PluginSheet.close(sheet) }
    }

    @JvmStatic
    fun openWebAuth(request: Long, url: String, callbackURL: String) {
        mainHandler.post {
            val activity = activeActivity()
            if (activity == null || activity.isFinishing || activity.isDestroyed) {
                Native.completeWebAuth(request, null, null, "unavailable")
                return@post
            }
            val webView = WebView(activity)
            webView.layoutParams = android.view.ViewGroup.LayoutParams(
                android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                (activity.resources.displayMetrics.heightPixels * 0.68f).toInt(),
            )
            webView.settings.javaScriptEnabled = true
            webView.settings.domStorageEnabled = true
            android.webkit.CookieManager.getInstance().setAcceptCookie(true)
            Native.webAuthInitialCookies(request, android.webkit.CookieManager.getInstance().getCookie(callbackURL).orEmpty())
            val completed = AtomicBoolean(false)
            lateinit var dialog: AlertDialog
            val finish: (String?, String?, String?) -> Unit = { resultURL, cookies, error ->
                if (completed.compareAndSet(false, true)) {
                    pendingWebAuth.remove(request)
                    webView.stopLoading()
                    dialog.dismiss()
                    webView.destroy()
                    Native.completeWebAuth(request, resultURL, cookies, error)
                }
            }
            dialog = AlertDialog.Builder(activity)
                .setTitle("Authorize")
                .setView(webView)
                .setNegativeButton("Cancel") { _, _ -> finish(null, null, "cancelled") }
                .create()
            webView.webViewClient = object : WebViewClient() {
                override fun shouldOverrideUrlLoading(view: WebView, navigation: WebResourceRequest): Boolean {
                    val address = navigation.url.toString()
                    if (navigation.isForMainFrame && Native.webAuthIsCallback(request, address)) {
                        val cookies = Native.webAuthNewCookies(request, android.webkit.CookieManager.getInstance().getCookie(address).orEmpty()).orEmpty()
                        finish(address, cookies, null)
                        return true
                    }
                    return false
                }
            }
            dialog.setOnCancelListener { finish(null, null, "cancelled") }
            dialog.setOnDismissListener { finish(null, null, "cancelled") }
            dialog.show()
            pendingWebAuth[request] = PendingWebAuth(WeakReference(activity), finish)
            runCatching { webView.loadUrl(url) }.onFailure { finish(null, null, "unavailable") }
        }
    }

    @JvmStatic
    fun cancelWebAuth(request: Long) {
        mainHandler.post { pendingWebAuth[request]?.finish?.invoke(null, null, "cancelled") }
    }

    @JvmStatic
    fun pickFile(request: Long, extensions: String) {
        mainHandler.post {
            if (pendingFilePick != null) {
                Native.completeFilePick(request, null, null, "picker_busy")
                return@post
            }
            val activity = activeActivity()
            if (activity == null || activity.isFinishing || activity.isDestroyed) {
                Native.completeFilePick(request, null, null, "picker_unavailable")
                return@post
            }
            val mimeTypes = extensions.split('\n').mapNotNull { MimeTypeMap.getSingleton().getMimeTypeFromExtension(it) }.distinct()
            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType(if (mimeTypes.size == 1) mimeTypes.first() else "*/*")
            if (mimeTypes.isNotEmpty()) intent.putExtra(Intent.EXTRA_MIME_TYPES, mimeTypes.toTypedArray())
            pendingFilePick = request
            runCatching { activity.startActivityForResult(intent, PICK_FILE_REQUEST) }
                .onFailure {
                    pendingFilePick = null
                    Native.completeFilePick(request, null, null, "picker_unavailable")
                }
        }
    }

    @JvmStatic
    fun cancelFilePick(request: Long) {
        mainHandler.post {
            if (pendingFilePick != request) return@post
            pendingFilePick = null
            activeActivity()?.let { activity -> runCatching { activity.finishActivity(PICK_FILE_REQUEST) } }
        }
    }

    @JvmStatic
    fun exportBackup() {
        mainHandler.post {
            val activity = activeActivity()
            if (activity == null) return@post
            val contents = runCatching { Native.exportBackup() }.getOrNull()
            if (contents.isNullOrEmpty()) return@post showBackupStatus(activity, "Could not create the backup")
            pendingExport = contents
            val intent = Intent(Intent.ACTION_CREATE_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("application/toml")
                .putExtra(Intent.EXTRA_TITLE, "astral-backup.toml")
            runCatching { activity.startActivityForResult(intent, EXPORT_BACKUP_REQUEST) }
                .onFailure {
                    pendingExport = null
                    showBackupStatus(activity, "Could not open the document picker")
                }
        }
    }

    @JvmStatic
    fun syncChooseFolder() {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
            .addFlags(Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        startDocumentPicker(intent, SYNC_FOLDER_REQUEST)
    }

    @JvmStatic
    fun invokeHost(frame: ByteArray): Boolean {
        val host = guestHost ?: return false
        val invoke = hostInvoke ?: return false
        resending.set(true)
        return try {
            invoke.invoke(host, frame)
            true
        } catch (error: Throwable) {
            Log.error("Failed to send a host call to Phoenix", error)
            false
        } finally {
            resending.set(false)
        }
    }

    @JvmStatic
    fun importBackup() {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType("*/*")
            .putExtra(Intent.EXTRA_MIME_TYPES, arrayOf("application/toml", "text/plain"))
        startDocumentPicker(intent, IMPORT_BACKUP_REQUEST)
    }

    @JvmStatic
    fun refreshEmoji() {
        EmojiComposer.refresh()
        handler.post { if (guestHost != null) Native.pendingUpdates()?.let(::apply) }
    }

    @JvmStatic
    fun dispatchGateway(message: String) {
        handler.post { GatewaySession.dispatchLocal(message) }
    }

    @JvmStatic
    fun sendGateway(message: String) {
        handler.post { GatewaySession.send(message) }
    }

    @JvmStatic
    fun restartGatewaySession() = NetworkHooks.restartGatewaySession()

    @JvmStatic
    fun discordRequest(id: Long, method: String, path: String, body: String) = PhoenixOkHttp.sendDiscordRequest(id, method, path, body)

    @JvmStatic
    fun deliver(ops: ByteArray) {
        handler.post { apply(ops) }
    }

    private fun apply(ops: ByteArray) {
        val host = guestHost ?: return
        val method = applyOps ?: return
        delivering.set(true)
        try {
            method.invoke(host, ops, ops.size)
            Native.refreshBack()
            scheduleTween()
        } catch (error: Throwable) {
            Log.error("Failed to deliver astral's ViewWire update", error)
        } finally {
            delivering.set(false)
        }
    }

    private fun scheduleTween() {
        if (!tweening.compareAndSet(false, true)) return
        handler.postDelayed(::tweenFrame, TWEEN_FRAME_MS)
    }

    private fun tweenFrame() {
        try {
            val frame = Native.tweenFrame(SystemClock.uptimeMillis().toDouble())
            if (guestHost != null) frame?.let(::apply)
        } finally {
            tweening.set(false)
            if (runCatching { Native.tweensActive() }.getOrDefault(false)) scheduleTween()
        }
    }

    private fun retry() {
        try {
            if (guestHost != null) Native.pendingUpdates()?.let(::apply)
            scheduleTween()
        } finally {
            handler.postDelayed(::retry, RETRY_INTERVAL_MS)
        }
    }
}
