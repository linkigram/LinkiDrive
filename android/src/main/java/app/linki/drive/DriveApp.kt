package app.linki.drive

import android.app.Application
import android.content.ContentValues
import android.net.Uri
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.widget.Toast
import androidx.compose.runtime.*
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

object Bridge {
    init { System.loadLibrary("linkidrive_android") }
    external fun request(op: String, data: String): String
    lateinit var receive: (String) -> Unit
    fun event(data: String) = receive(data)
}

fun obj(vararg args: Pair<String, Any>) = JSONObject(mapOf(*args))
fun JSONArray.rows() = List(length()) { getJSONObject(it) }

private fun deviceKey(root: File): String {
    val alias = "LinkiDrive.device"
    val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    val wrapped = File(root, "device.bin")
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    val raw = if (wrapped.exists()) {
        val bytes = wrapped.readBytes()
        cipher.init(Cipher.DECRYPT_MODE, store.getKey(alias, null) as SecretKey,
            GCMParameterSpec(128, bytes, 0, 12))
        cipher.doFinal(bytes, 12, bytes.size - 12)
    } else {
        check(!File(root, "keys.db").exists())
        val gen = KeyGenerator.getInstance("AES", "AndroidKeyStore")
        gen.init(KeyGenParameterSpec.Builder(alias,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes("GCM").setEncryptionPaddings("NoPadding").build())
        cipher.init(Cipher.ENCRYPT_MODE, gen.generateKey())
        val bytes = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val tmp = File(root, "device.tmp")
        tmp.writeBytes(cipher.iv + cipher.doFinal(bytes))
        check(tmp.renameTo(wrapped))
        bytes
    }
    return Base64.encodeToString(raw, Base64.NO_WRAP).also { raw.fill(0) }
}

class DriveApp : Application() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val auth = Mutex()
    private val exports = Mutex()
    private suspend fun downloads() = File(call("android_exports") as String)
    var state by mutableStateOf(obj("stage" to "starting"))
    val stage get() = state.getString("stage")
    var files by mutableStateOf(emptyList<JSONObject>())
    var jobs by mutableStateOf(emptyList<JSONObject>())
    var error by mutableStateOf("")
    var busy by mutableStateOf(0)
    var proxy by mutableStateOf(false)
    var backup by mutableStateOf("")
    var preview by mutableStateOf<android.graphics.Bitmap?>(null)
    private var initialized = false
    private var revision = 0

    override fun onCreate() {
        super.onCreate()
        start()
    }
    fun start() = task {
        auth.withLock {
            if (!initialized) {
                Bridge.receive = { message -> scope.launch { handle(JSONArray(message)) } }
                withContext(Dispatchers.IO) {
                    call("init", obj("lib" to applicationInfo.nativeLibraryDir + "/libtdjson.so",
                        "dir" to noBackupFilesDir.path, "key" to deviceKey(noBackupFilesDir)))
                }
                call("native_handshake")
                initialized = true
            }
            update()
        }
    }
    private suspend fun call(op: String, args: JSONObject = JSONObject()): Any =
        withContext(Dispatchers.IO) {
            val result = JSONObject(Bridge.request(op, args.toString()))
            if (result.has("error")) error(result.getString("error"))
            result.get("value")
        }

    private fun task(block: suspend () -> Unit) = scope.launch {
        busy++
        try { block() }
        catch (e: CancellationException) { throw e }
        catch (e: Throwable) {
            error = when (val code = e.message.orEmpty()) {
                "PHONE_NUMBER_INVALID" -> "Проверьте номер телефона и код страны."
                "PHONE_CODE_INVALID", "PHONE_CODE_EXPIRED" -> "Код неверный или устарел."
                "PASSWORD_HASH_INVALID" -> "Неверный облачный пароль."
                "CHANNEL_UNAVAILABLE" -> "Не удалось открыть сохранённый канал. Проверьте доступ и повторите вход."
                "RECOVERY", "KEY", "INTEGRITY" -> "Проверьте ключ восстановления и целостность данных."
                "BUSY" -> "Сначала остановите передачи."
                "NAME", "EXISTS", "DUPLICATE" -> "Проверьте имя. Возможно, оно уже занято."
                "NETWORK", "TIMEOUT" -> "Проверьте подключение к сети."
                "EXPORT" -> "Не удалось сохранить файл. Освободите место и повторите экспорт в разделе передач."
                else -> if (code.matches(Regex("[A-Z_0-9]+(/[a-zA-Z]+)?")))
                    "Не удалось выполнить операцию ($code)." else "Ошибка операции. Проверьте данные и свободное место."
            }
        } finally { busy-- }
    }
    private fun handle(event: JSONArray) {
        when (event.getString(0)) {
            "auth" -> task { auth.withLock { if (initialized && stage != "backup") update() } }
            "index" -> if (stage == "ready") task { reload() }
            "queue" -> jobs = event.getJSONArray(1).rows()
            "progress" -> {
                val job = event.getJSONObject(1)
                jobs = jobs.map { if (it.getString("id") == job.getString("id")) job else it }
            }
            "completed" -> if (stage == "ready") export()
            "warning" -> error = when (event.optString(1)) {
                "INTEGRITY" -> "Часть записей не прошла проверку целостности."
                "PROXY_START" -> "TG WS Proxy недоступен. Включено прямое подключение."
                "ORPHAN" -> "Запись удалена, но в канале остались зашифрованные части."
                else -> "Не удалось завершить синхронизацию. Проверьте соединение и обновите список."
            }
        }
    }
    private suspend fun reload() {
        val ticket = ++revision
        val rows = (call("list") as JSONArray).rows()
        if (ticket == revision) files = rows
    }
    private suspend fun update(op: String = "state", args: JSONObject = JSONObject()) {
        val fresh = call(op, args) as JSONObject
        val entering = stage != "ready" && fresh.getString("stage") == "ready"
        if (fresh.getString("stage") !in listOf("starting", "closed", "unconfigured")) {
            proxy = call("proxy") as Boolean
        }
        state = fresh
        if (entering) {
            reload()
            jobs = (call("queue") as JSONArray).rows()
            call("limit", obj("count" to 2))
            export()
        }
        if (stage == "closed") {
            files = emptyList()
            jobs = emptyList()
            backup = ""
            preview = null
        }
    }
    fun runOp(op: String, vararg args: Pair<String, Any>) = task {
        val data = obj(*args)
        when (op) {
            "create", "restore", "state" -> auth.withLock { update(op, data) }
            "proxy" -> proxy = call(op, data) as Boolean
            "preview" -> {
                val bitmap = withContext(Dispatchers.Default) {
                    val bytes = Base64.decode(call(op, data).toString().substringAfter(","), Base64.DEFAULT)
                    checkNotNull(android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size))
                }
                if (stage == "ready") preview = bitmap
            }
            "backup" -> backup = call(op).toString()
            "sync" -> { call(op); reload() }
            "download" -> call(op, data.put("dir", downloads().path))
            else -> call(op, data)
        }
    }

    fun upload(uris: List<Uri>, parent: String) = task {
        withContext(Dispatchers.IO) {
            for (uri in uris) {
                val name = contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME),
                    null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null } ?: error("NAME")
                if (name.isBlank() || name in listOf(".", "..") || '/' in name || '\\' in name) error("NAME")
                val dir = File(noBackupFilesDir, "uploads/" + UUID.randomUUID())
                check(dir.mkdirs())
                val target = File(dir, name)
                try {
                    checkNotNull(contentResolver.openInputStream(uri)).use { input ->
                        target.outputStream().use { input.copyTo(it) }
                    }
                    call("upload", obj("paths" to JSONArray().put(target.path), "parent" to parent))
                } catch (e: Throwable) {
                    target.delete()
                    dir.delete()
                    throw e
                }
            }
        }
    }
    fun export() = task {
        exports.withLock {
            withContext(Dispatchers.IO) {
                val media = MediaStore.Downloads.EXTERNAL_CONTENT_URI
                for (file in downloads().listFiles().orEmpty()) {
                    if (!file.isFile) continue
                    val values = ContentValues().apply {
                        put(MediaStore.MediaColumns.DISPLAY_NAME, file.name)
                        put(MediaStore.MediaColumns.RELATIVE_PATH, "Download/LinkiDrive")
                        put(MediaStore.MediaColumns.IS_PENDING, 1)
                    }
                    val uri = contentResolver.insert(media, values) ?: error("EXPORT")
                    try {
                        checkNotNull(contentResolver.openOutputStream(uri)).use { out ->
                            file.inputStream().use { it.copyTo(out) }
                        }
                        values.clear()
                        values.put(MediaStore.MediaColumns.IS_PENDING, 0)
                        check(contentResolver.update(uri, values, null, null) == 1)
                    } catch (e: Exception) {
                        contentResolver.delete(uri, null, null)
                        error("EXPORT")
                    }
                    file.delete()
                    withContext(Dispatchers.Main) {
                        Toast.makeText(this@DriveApp, "Сохранено в Download/LinkiDrive", Toast.LENGTH_SHORT).show()
                    }
                }
            }
        }
    }
}
