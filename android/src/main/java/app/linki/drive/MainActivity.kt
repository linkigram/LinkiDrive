package app.linki.drive

import android.graphics.Bitmap
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.input.*
import androidx.compose.ui.unit.dp
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import kotlin.system.exitProcess

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        enableEdgeToEdge()
        val app = application as DriveApp
        setContent {
            val palette = if (isSystemInDarkTheme()) darkColorScheme(primary = Color(0xffbcc4ff))
                else lightColorScheme(primary = Color(0xff4254c8))
            MaterialTheme(colorScheme = palette) {
                Surface(Modifier.fillMaxSize()) {
                    Box(Modifier.fillMaxSize().safeDrawingPadding().imePadding()) {
                        if (app.stage == "ready") Browser(app)
                        else Login(app) { finishAndRemoveTask(); exitProcess(0) }
                        if (app.busy > 0) LinearProgressIndicator(Modifier.fillMaxWidth())
                    }
                    if (app.error.isNotEmpty()) AlertDialog(
                        onDismissRequest = { app.error = "" }, text = { Text(app.error) },
                        confirmButton = { TextButton({ app.error = "" }) { Text("Понятно") } })
                }
            }
        }
    }
}

@Composable
fun Connection(app: DriveApp) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween) {
        Text("TG WS Proxy")
        Switch(checked = app.proxy, onCheckedChange = { app.runOp("proxy", "enabled" to it) },
            enabled = app.busy == 0)
    }
}

@Composable
fun RecoveryKey(key: String) {
    Text("Сохраните ключ в менеджере паролей. Он понадобится для доступа с другого устройства. Не передавайте его другим людям.")
    SelectionContainer { Text(key, style = MaterialTheme.typography.titleMedium) }
}

@Composable
private fun Login(app: DriveApp, close: () -> Unit) {
    val step = app.stage
    var value by remember(step) { mutableStateOf("") }
    val enabled = app.busy == 0
    val wide = Modifier.fillMaxWidth()
    Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp), Alignment.Center) {
        Column(Modifier.widthIn(max = 420.dp).fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Image(painterResource(R.drawable.logo), null, Modifier.size(64.dp))
            Text("LinkiDrive", style = MaterialTheme.typography.headlineLarge)
            when (step) {
                "starting" -> {
                    Text("Подключаемся…")
                    if (enabled) OutlinedButton({ app.start() }) { Text("Повторить") }
                }
                "closed" -> Button(close, wide) { Text("Закрыть приложение") }
                "unconfigured" -> Text("В сборке отсутствуют параметры приложения.")
                "unsupported" -> Text("Этот способ входа пока недоступен.")
                "create" -> {
                    Text("Канал LinkiDrive не найден. Создать приватный канал для зашифрованных файлов?")
                    Button({ app.runOp("create") }, wide, enabled) { Text("Создать хранилище") }
                    OutlinedButton({ app.runOp("state") }, wide, enabled) { Text("Повторить поиск") }
                }
                "backup" -> {
                    RecoveryKey(app.state.getString("key"))
                    Button({ app.runOp("state") }, wide, enabled) { Text("Ключ сохранён") }
                }
                "qr" -> {
                    Text("На другом устройстве откройте Telegram → Настройки → Устройства → Подключить устройство.")
                    val link = app.state.getString("link")
                    val qr = remember(link) {
                        val m = QRCodeWriter().encode(link, BarcodeFormat.QR_CODE, 768, 768)
                        val pixels = IntArray(768 * 768) { if (m[it % 768, it / 768]) -16777216 else -1 }
                        Bitmap.createBitmap(pixels, 768, 768, Bitmap.Config.ARGB_8888).asImageBitmap()
                    }
                    Image(qr, "QR для входа", Modifier.size(256.dp).align(Alignment.CenterHorizontally))
                    OutlinedButton({ app.runOp("login", "mode" to "phone", "value" to value) }, wide,
                        enabled && value.isNotBlank()) { Text("Войти по номеру") }
                    OutlinedTextField(value, { value = it }, wide, label = { Text("Номер телефона") }, singleLine = true)
                }
                else -> {
                    val label = when (step) {
                        "phone" -> "Номер телефона"
                        "email" -> "Электронная почта"
                        "emailCode" -> "Код из письма"
                        "password" -> "Облачный пароль"
                        "restore" -> "Ключ восстановления"
                        else -> "Код входа"
                    }
                    Text(if (step == "restore") "Канал найден. Введите ключ из настроек LinkiDrive на другом устройстве."
                        else "Вход через Telegram", style = MaterialTheme.typography.titleLarge)
                    OutlinedTextField(value, { value = it }, wide, label = { Text(label) }, singleLine = true,
                        placeholder = { if (step == "phone") Text("+7 900 000 00 00") },
                        visualTransformation = if (step in listOf("password", "restore"))
                            PasswordVisualTransformation() else VisualTransformation.None,
                        keyboardOptions = KeyboardOptions(keyboardType = when (step) {
                            "phone" -> KeyboardType.Phone
                            "password", "restore" -> KeyboardType.Password
                            "email" -> KeyboardType.Email
                            "code", "emailCode" -> KeyboardType.Number
                            else -> KeyboardType.Text
                        }))
                    Button({
                        if (step == "restore") app.runOp("restore", "key" to value.trim())
                        else app.runOp("login", "mode" to step, "value" to if (step == "password") value else value.trim())
                    }, wide.height(50.dp), enabled && value.isNotBlank()) { Text("Продолжить") }
                    if (step == "phone") OutlinedButton({ app.runOp("login", "mode" to "qr") }, wide, enabled) {
                        Text("Войти по QR-коду")
                    }
                    if (app.state.optBoolean("resend")) TextButton({ app.runOp("login", "mode" to "resend") },
                        enabled = enabled) { Text("Отправить код повторно") }
                }
            }
            if (step in listOf("phone", "qr", "code", "password", "email", "emailCode")) Connection(app)
            if (step in listOf("restore", "create")) TextButton({ app.runOp("logout") }, enabled = enabled) {
                Text("Выйти из аккаунта")
            }
        }
    }
}
