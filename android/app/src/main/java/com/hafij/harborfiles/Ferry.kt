package com.hafij.harborfiles

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.provider.Settings
import androidx.annotation.Keep
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import kotlin.concurrent.thread

/** The native part: android/ferry. Everything goes over in JSON. */
@Keep
object FerryNative {
    /** null, or why it did not start. */
    @JvmStatic external fun start(config: String, sink: Sink): String?
    @JvmStatic external fun call(command: String): String
    @JvmStatic external fun stop()

    @Keep
    interface Sink { @Keep fun onEvent(json: String) }
}

data class FerryPeer(val id: String, val name: String, val os: String, val trusted: Boolean, val here: Boolean)
data class FerryOffer(val id: Long, val transfer: Long, val from: String, val trusted: Boolean, val names: List<String>, val files: Int, val bytes: Long)
data class FerryMove(val transfer: Long, val who: String, val receiving: Boolean, val done: Long = 0, val total: Long = 0)

const val FERRY_PORT = 8767

/** "192.168.1.5" or "192.168.1.5:9000" as Ferry wants it; null when it is not an address. */
fun ferryAddress(text: String): String? {
    val m = Regex("""(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})(?::(\d{1,5}))?""").matchEntire(text.trim()) ?: return null
    val g = m.groupValues
    if ((1..4).any { g[it].toInt() > 255 }) return null
    val port = g[5].ifEmpty { FERRY_PORT.toString() }.toInt()
    return if (port in 1..65535) "${g.subList(1, 5).joinToString(".") { it.toInt().toString() }}:$port" else null
}

/**
 * Sends files straight to nearby devices, encrypted: Reefora Files
 * on a PC or on another phone. All state is touched on the
 * main thread only.
 */
object Ferry {
    var on by mutableStateOf(false)
        internal set
    var everyone by mutableStateOf(false)
        private set
    var trouble by mutableStateOf("")
        private set
    var peers by mutableStateOf(listOf<FerryPeer>())
        private set
    val moves = mutableStateMapOf<Long, FerryMove>()
    val offers = mutableStateListOf<FerryOffer>()
    /** Pairing: the other device and the code both must show. */
    var code by mutableStateOf<Pair<String, String>?>(null)
        private set
    var message by mutableStateOf<String?>(null)
    /** Counts received files, so open lists read their folder again. */
    var arrived by mutableIntStateOf(0)
        private set

    val inbox: File get() = File(PHONE_ROOT, "Download/Ferry")

    private fun call(vararg kv: Pair<String, Any?>): JSONObject {
        val o = JSONObject()
        kv.forEach { (k, v) -> o.put(k, if (v is List<*>) JSONArray(v) else v) }
        return runCatching { JSONObject(FerryNative.call(o.toString())) }.getOrDefault(JSONObject())
    }

    fun look() {
        if (!on) { peers = emptyList(); everyone = false; return }
        val s = call("do" to "state")
        everyone = s.optBoolean("everyone")
        fun list(k: String, here: Boolean) = s.optJSONArray(k)?.let { a ->
            (0 until a.length()).map { a.getJSONObject(it) }.map { FerryPeer(it.getString("id"), it.getString("name"), it.optString("os"), it.optBoolean("trusted"), here) }
        }.orEmpty()
        val near = list("peers", true)
        peers = near + list("trusted", false).filter { t -> near.none { it.id == t.id } }
    }

    fun letEveryone(yes: Boolean) { call("do" to "everyone", "on" to yes); look() }
    fun refresh() { call("do" to "refresh"); look() }
    fun pair(p: FerryPeer) = said(call("do" to "pair", "peer" to p.id))
    fun forget(p: FerryPeer) { said(call("do" to "forget", "peer" to p.id)); look() }
    fun cancel(t: Long) { call("do" to "cancel", "transfer" to t) }

    /** Pairings answered here whose end was not reported yet: such an end must not close a newer code. */
    private val answered = HashMap<String, Int>()

    fun confirm(same: Boolean) {
        val c = code ?: return
        code = null
        answered[c.first] = (answered[c.first] ?: 0) + 1
        call("do" to "confirm", "peer" to c.first, "ok" to same)
    }

    fun nameOf(id: String) = peers.firstOrNull { it.id == id }?.name ?: "the other device"

    fun send(p: FerryPeer, paths: List<String>) = sent(call("do" to "send", "peer" to p.id, "paths" to paths), p.name)
    fun sendTo(address: String, paths: List<String>) = sent(call("do" to "sendTo", "address" to address, "paths" to paths), address)

    private fun sent(r: JSONObject, who: String): Boolean {
        if (!said(r)) return false
        val t = r.optLong("transfer")
        moves[t] = FerryMove(t, who, receiving = false)
        message = "Offered to $who. Accept it there."
        return true
    }

    private fun said(r: JSONObject): Boolean {
        val e = r.optString("error")
        if (e.isNotEmpty()) message = "Ferry: $e"
        return e.isEmpty()
    }

    fun answer(o: FerryOffer, take: Boolean) {
        if (!offers.remove(o)) return
        if (!take) { call("do" to "reject", "id" to o.id); return }
        if (!inbox.isDirectory && !inbox.mkdirs()) {
            call("do" to "reject", "id" to o.id)
            message = "The folder Download/Ferry can't be made"
            return
        }
        moves[o.transfer] = FerryMove(o.transfer, o.from, receiving = true, total = o.bytes)
        call("do" to "accept", "id" to o.id, "dest" to inbox.path)
    }

    /** One event of the native part, on the main thread. */
    internal fun heard(ctx: Context, e: JSONObject) {
        when (e.optString("ev")) {
            "status" -> trouble = e.optString("trouble")
            "peers" -> look()
            "offer", "receiving" -> {
                val names = e.optJSONArray("names")
                val o = FerryOffer(e.getLong("id"), e.getLong("transfer"), e.optString("from"), e.optBoolean("trusted"),
                    (0 until (names?.length() ?: 0)).map { names!!.getString(it) }, e.optInt("files"), e.optLong("bytes"))
                if (e.optString("ev") == "receiving") moves[o.transfer] = FerryMove(o.transfer, o.from, true, 0, o.bytes)
                else offers.add(o)
            }
            "progress" -> moves[e.getLong("transfer")]?.let { moves[it.transfer] = it.copy(done = e.optLong("done"), total = e.optLong("total")) }
            "code" -> code = e.optString("peer") to e.optString("code")
            "paired" -> {
                look()
                val peer = e.optString("peer")
                val open = answered[peer] ?: 0
                if (open > 0) answered[peer] = open - 1 else if (code?.first == peer) code = null
                message = if (e.optBoolean("ok")) "Paired with ${nameOf(e.optString("peer"))}" else "Not paired"
            }
            "finished" -> finished(ctx, e)
        }
    }

    private fun finished(ctx: Context, e: JSONObject) {
        val t = e.getLong("transfer")
        offers.firstOrNull { it.transfer == t }?.let { offers.remove(it); message = "${it.from} took the offer back" }
        val m = moves.remove(t) ?: return
        val paths = e.optJSONArray("paths")?.let { a -> (0 until a.length()).map(a::getString) }.orEmpty()
        message = when {
            e.optBoolean("ok") && m.receiving -> "${paths.size} from ${m.who} in Download/Ferry"
            e.optBoolean("ok") -> "${m.who} has the files"
            e.optBoolean("cancelled") -> "Ferry stopped. Send the same files again to continue."
            else -> "Ferry with ${m.who} failed: ${e.optString("error").ifEmpty { "the connection ended" }}"
        }
        if (m.receiving && paths.isNotEmpty()) {
            arrived++
            // a folder's files are only found one by one
            thread { rescan(ctx, paths.flatMap { p -> File(p).walkTopDown().filter(File::isFile).take(5000).map(File::getPath).toList() }) }
        }
    }

    internal fun over() {
        on = false; everyone = false; trouble = ""; peers = emptyList(); code = null
        moves.clear(); offers.clear(); answered.clear()
    }
}

/** Keeps Ferry running, also while the app is in the background. */
class FerryService : Service() {
    private val main = Handler(Looper.getMainLooper())
    private var multicast: WifiManager.MulticastLock? = null
    private var wake: PowerManager.WakeLock? = null
    private var alive = true

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            STOP -> { shutdown(); return START_NOT_STICKY }
            YES, NO -> {
                val id = intent.getLongExtra("offer", -1)
                Ferry.offers.firstOrNull { it.id == id }?.let { Ferry.answer(it, intent.action == YES) }
                getSystemService(NotificationManager::class.java).cancel(offerNote(id))
                if (!Ferry.on) stopSelf() else refreshNote()
                return START_NOT_STICKY
            }
        }
        startForeground(NOTE, note(), ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
        if (Ferry.on || starting) return START_NOT_STICKY
        starting = true
        // without this Android drops the packets devices find each other with
        multicast = (applicationContext.getSystemService(WIFI_SERVICE) as WifiManager).createMulticastLock("harbor:ferry").apply { acquire() }
        val config = JSONObject().put("name", deviceName()).put("state", File(noBackupFilesDir, "ferry").path)
            .put("inbox", Ferry.inbox.path).put("port", FERRY_PORT).put("auto", Prefs(this).ferryAuto)
        thread {
            val error = runCatching {
                System.loadLibrary("harborferry")
                if (Prefs(this).ferryAuto) Ferry.inbox.mkdirs()
                FerryNative.start(config.toString(), object : FerryNative.Sink {
                    override fun onEvent(json: String) { main.post { if (alive) event(JSONObject(json)) } }
                })
            }.getOrElse { if (it is UnsatisfiedLinkError) "this phone's processor is not supported" else it.message ?: "unknown error" }
            main.post {
                starting = false
                if (error != null) { Ferry.message = "Ferry could not start: $error"; shutdown() }
                else if (!alive) thread { FerryNative.stop() }
                else { Ferry.on = true; Ferry.look() }
            }
        }
        return START_NOT_STICKY
    }

    private fun event(e: JSONObject) {
        Ferry.heard(applicationContext, e)
        val nm = getSystemService(NotificationManager::class.java)
        when (e.optString("ev")) {
            "offer" -> if (!MainActivity.visible) Ferry.offers.lastOrNull()?.let { nm.notify(offerNote(it.id), offerNotification(it)) }
            "code" -> if (!MainActivity.visible) nm.notify(CODE_NOTE, tap("Pair with ${Ferry.nameOf(e.optString("peer"))}?", "Open Reefora Files to compare the code").build())
            "finished" -> {
                nm.activeNotifications.filter { it.id >= OFFERS && Ferry.offers.none { o -> offerNote(o.id) == it.id } }.forEach { nm.cancel(it.id) }
                if (!MainActivity.visible) Ferry.message?.let { nm.notify(DONE_NOTE, tap("Ferry", it).build()) }
            }
        }
        val busy = Ferry.moves.isNotEmpty()
        if (busy && wake == null) wake = (getSystemService(POWER_SERVICE) as PowerManager)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "harbor:ferry").apply { acquire(3 * 3600_000L) }
        if (!busy) { runCatching { wake?.release() }; wake = null }
        refreshNote()
    }

    private var shown = ""
    private fun refreshNote() {
        val m = Ferry.moves.values.firstOrNull()
        val key = m?.let { "${it.transfer} ${percent(it)}" } ?: ""
        if (key != shown) { shown = key; getSystemService(NotificationManager::class.java).notify(NOTE, note()) }
    }

    private fun percent(m: FerryMove) = if (m.total > 0) (m.done * 100 / m.total).toInt() else 0

    private fun open(): PendingIntent = PendingIntent.getActivity(this, 7,
        Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP).putExtra(MainActivity.EXTRA_FERRY, true),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

    private fun act(what: String, offer: Long = -1): PendingIntent = PendingIntent.getService(this, offerNote(offer),
        Intent(this, FerryService::class.java).setAction(what).putExtra("offer", offer), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

    private fun channel(id: String, name: String, level: Int): String {
        getSystemService(NotificationManager::class.java).createNotificationChannel(NotificationChannel(id, name, level))
        return id
    }

    private fun note(): Notification {
        val m = Ferry.moves.values.firstOrNull()
        val b = Notification.Builder(this, channel("ferry", "Ferry is on", NotificationManager.IMPORTANCE_LOW))
            .setSmallIcon(android.R.drawable.stat_sys_upload).setOngoing(true).setContentIntent(open())
            .addAction(Notification.Action.Builder(null, "Turn off", act(STOP)).build())
        if (m == null) b.setContentTitle("Ferry is on").setContentText("Nearby devices can find this phone")
        else b.setContentTitle(if (m.receiving) "Receiving from ${m.who}" else "Sending to ${m.who}")
            .setContentText(if (m.total > 0) "${fmtSize(m.done)} of ${fmtSize(m.total)}" else "Waiting for the other device…")
            .setProgress(100, percent(m), m.total == 0L)
        return b.build()
    }

    private fun tap(title: String, text: String) = Notification.Builder(this, channel("ferry-ask", "Files offered to you", NotificationManager.IMPORTANCE_HIGH))
        .setSmallIcon(android.R.drawable.stat_sys_download_done).setContentTitle(title).setContentText(text).setAutoCancel(true).setContentIntent(open())

    // no file names: this may show on a locked screen
    private fun offerNotification(o: FerryOffer) = tap("${o.from} wants to send you files", "${o.files} files, ${fmtSize(o.bytes)}")
        .addAction(Notification.Action.Builder(null, "Accept", act(YES, o.id)).build())
        .addAction(Notification.Action.Builder(null, "Decline", act(NO, o.id)).build()).build()

    private fun deviceName(): String =
        (runCatching { Settings.Global.getString(contentResolver, "device_name") }.getOrNull())?.takeIf { it.isNotBlank() } ?: Build.MODEL ?: "Phone"

    private fun shutdown() {
        if (!alive) return
        alive = false
        val was = Ferry.on
        Ferry.over()
        if (was) thread { FerryNative.stop() }
        runCatching { multicast?.release() }
        runCatching { wake?.release() }
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() { shutdown(); super.onDestroy() }

    companion object {
        private const val NOTE = 20
        private const val CODE_NOTE = 21
        private const val DONE_NOTE = 22
        private const val OFFERS = 1000
        private const val STOP = "stop"
        private const val YES = "yes"
        private const val NO = "no"
        private var starting = false
        private fun offerNote(id: Long) = OFFERS + (id % 100_000).toInt().coerceAtLeast(0)

        fun start(ctx: Context) { ctx.startForegroundService(Intent(ctx, FerryService::class.java)) }
        fun stop(ctx: Context) { ctx.stopService(Intent(ctx, FerryService::class.java)) }

        /** Goes on where the user left it, when the app is opened. */
        fun ensure(ctx: Context) {
            if (Prefs(ctx).ferryOn && !Ferry.on && !starting) runCatching { start(ctx) }
        }
    }
}
