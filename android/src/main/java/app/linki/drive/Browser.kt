@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package app.linki.drive

import android.text.format.Formatter
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

private val JSONObject.id get() = getString("id")
private val JSONObject.name get() = getString("name")
private val JSONObject.folder get() = getBoolean("folder")
private val JSONObject.ids get() = JSONArray().put(id)
private val tabs = listOf("Файлы", "Недавние", "Избранное", "Передачи", "Профиль")
private val icons = listOf(Icons.Outlined.Folder, Icons.Outlined.History, Icons.Outlined.StarOutline,
    Icons.Outlined.SwapVert, Icons.Outlined.AccountCircle)

@Composable
fun Browser(app: DriveApp) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    var parent by rememberSaveable { mutableStateOf("") }
    var search by rememberSaveable { mutableStateOf("") }
    var dialog by remember { mutableStateOf("") }
    var item by remember { mutableStateOf(JSONObject()) }
    var name by remember { mutableStateOf("") }
    val current = app.files.find { it.id == parent }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) {
        if (it.isNotEmpty()) app.upload(it, parent)
    }
    fun back() {
        when {
            search.isNotEmpty() -> search = ""
            tab != 0 -> tab = 0
            else -> parent = current?.optString("parent").orEmpty()
        }
    }
    BackHandler(tab != 0 || parent.isNotEmpty() || search.isNotEmpty()) { back() }
    LaunchedEffect(app.files) { if (current == null) parent = "" }
    val entries = remember(app.files, tab, search, parent) {
        val filtered = app.files.filter {
            it.name.contains(search.trim(), true) && when (tab) {
                0 -> search.isNotBlank() || it.getString("parent") == parent
                1 -> !it.folder
                2 -> it.getBoolean("favorite")
                else -> false
            }
        }
        if (tab == 1) filtered.sortedByDescending { it.getLong("date") }
        else filtered.sortedWith(compareByDescending<JSONObject> { it.folder }.thenBy { it.name.lowercase() })
    }
    Scaffold(contentWindowInsets = WindowInsets(0),
        topBar = {
            TopAppBar(title = {
                Text(if (tab == 0) current?.name ?: "LinkiDrive" else tabs[tab],
                    maxLines = 1, overflow = TextOverflow.Ellipsis)
            }, navigationIcon = {
                if (tab == 0 && parent.isNotEmpty()) IconButton({ back() }) {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, "Назад")
                }
            }, actions = {
                if (tab == 0) IconButton({ dialog = "folder"; name = "" }) {
                    Icon(Icons.Outlined.CreateNewFolder, "Создать папку")
                }
                if (tab < 3) IconButton({ app.runOp("sync") }) { Icon(Icons.Outlined.Refresh, "Обновить") }
            })
        },
        bottomBar = {
            NavigationBar {
                tabs.forEachIndexed { index, title ->
                    NavigationBarItem(selected = tab == index, onClick = {
                        if (tab == 0 && index == 0) parent = ""
                        tab = index
                        search = ""
                    }, icon = {
                        BadgedBox(badge = { if (index == 3 && app.jobs.isNotEmpty()) Badge { Text(app.jobs.size.toString()) } }) {
                            Icon(icons[index], title)
                        }
                    }, label = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) }, alwaysShowLabel = false)
                }
            }
        },
        floatingActionButton = {
            if (tab == 0) ExtendedFloatingActionButton(
                text = { Text("Загрузить") }, icon = { Icon(Icons.Outlined.CloudUpload, null) },
                onClick = { picker.launch(arrayOf("*/*")) })
        }
    ) { padding ->
        key(tab, parent) {
            LazyColumn(Modifier.fillMaxSize().padding(padding), contentPadding = PaddingValues(bottom = 96.dp)) {
                when (tab) {
                    4 -> item {
                        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                            val profile = app.state.getJSONObject("profile")
                            Text(profile.getString("name"), style = MaterialTheme.typography.headlineSmall)
                            Text(if (profile.optBoolean("premium")) "Telegram Premium" else "Telegram")
                            Text("В облаке · " + Formatter.formatFileSize(app, app.files.sumOf { it.getLong("size") }))
                            Connection(app)
                            Text("Вложения из канала копируются в «Файлы». Оригинал в Telegram остаётся без шифрования LinkiDrive.")
                            OutlinedButton({ app.runOp("backup") }) { Text("Ключ восстановления") }
                            TextButton({ dialog = "logout" }) { Text("Выйти из аккаунта") }
                        }
                    }
                    3 -> {
                        if (app.jobs.isEmpty()) item { Text("Активных передач нет", Modifier.padding(24.dp)) }
                        items(app.jobs, key = { it.id }) { job -> Transfer(app, job) }
                        item { TextButton({ app.export() }, Modifier.padding(12.dp)) { Text("Повторить экспорт в Загрузки") } }
                    }
                    else -> {
                        item {
                            OutlinedTextField(search, { search = it }, Modifier.fillMaxWidth().padding(16.dp, 8.dp),
                                placeholder = { Text("Поиск по названию") }, singleLine = true,
                                leadingIcon = { Icon(Icons.Outlined.Search, null) },
                                trailingIcon = { if (search.isNotEmpty()) IconButton({ search = "" }) {
                                    Icon(Icons.Outlined.Close, "Очистить")
                                } }, shape = MaterialTheme.shapes.extraLarge)
                        }
                        if (entries.isEmpty()) item {
                            Text(if (search.isNotEmpty()) "Ничего не найдено" else "Здесь пока пусто", Modifier.padding(24.dp))
                        }
                        items(entries, key = { it.id }) { entry ->
                            fun options() { item = entry; dialog = "actions" }
                            ListItem(headlineContent = { Text(entry.name, maxLines = 2, overflow = TextOverflow.Ellipsis) },
                                supportingContent = { Text(if (entry.folder) "Папка" else Formatter.formatFileSize(app, entry.getLong("size"))) },
                                leadingContent = { Icon(if (entry.folder) Icons.Outlined.Folder else Icons.Outlined.InsertDriveFile,
                                    null, tint = MaterialTheme.colorScheme.primary) },
                                trailingContent = {
                                    Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                                        if (entry.getBoolean("favorite")) Icon(Icons.Outlined.Star, "Избранное", Modifier.size(18.dp))
                                        IconButton({ options() }) { Icon(Icons.Outlined.MoreVert, "Действия") }
                                    }
                                }, modifier = Modifier.clickable {
                                    if (entry.folder) { parent = entry.id; tab = 0; search = "" } else options()
                                })
                        }
                    }
                }
            }
        }
    }
    app.preview?.let { bitmap ->
        androidx.compose.ui.window.Dialog(onDismissRequest = { app.preview = null }) {
            Surface(shape = MaterialTheme.shapes.large) {
                Column {
                    Image(bitmap.asImageBitmap(), "Предпросмотр", Modifier.fillMaxWidth().weight(1f, fill = false))
                    TextButton({ app.preview = null }, Modifier.padding(8.dp)) { Text("Закрыть") }
                }
            }
        }
    }
    if (app.backup.isNotEmpty()) AlertDialog(onDismissRequest = { app.backup = "" },
        title = { Text("Ключ восстановления") }, text = { Column { RecoveryKey(app.backup) } },
        confirmButton = { TextButton({ app.backup = "" }) { Text("Закрыть") } })
    if (dialog == "actions" || dialog == "move") ModalBottomSheet(onDismissRequest = { dialog = "" }) {
        Text(item.name, Modifier.padding(20.dp), maxLines = 2, overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.titleLarge)
        if (dialog == "move") {
            fun move(id: String) { app.runOp("move", "ids" to item.ids, "parent" to id); dialog = "" }
            LazyColumn {
                item { Option("В корень") { move("") } }
                items(app.files.filter { it.folder && it.id != item.id }) { folder ->
                    Option(folder.name) { move(folder.id) }
                }
            }
        } else {
            if (!item.folder && item.getLong("size") in 1L..12582912L &&
                item.name.substringAfterLast('.').lowercase() in listOf("png", "jpg", "jpeg", "webp")) {
                Option("Предпросмотр") { app.runOp("preview", "id" to item.id); dialog = "" }
            }
            if (!item.folder) Option("Скачать в Загрузки") {
                app.runOp("download", "ids" to item.ids); dialog = ""
            }
            val fav = item.getBoolean("favorite")
            Option(if (fav) "Убрать из избранного" else "В избранное") {
                app.runOp("star", "ids" to item.ids, "on" to !fav); dialog = ""
            }
            Option("Переименовать") { name = item.name; dialog = "rename" }
            Option("Переместить") { dialog = "move" }
            Option("Удалить") { dialog = "delete" }
        }
    } else if (dialog.isNotEmpty()) {
        val edit = dialog == "rename" || dialog == "folder"
        AlertDialog(onDismissRequest = { dialog = "" },
            title = { Text(when(dialog) {
                "folder" -> "Новая папка"
                "rename" -> "Переименовать"
                "logout" -> "Выйти из аккаунта?"
                else -> "Удалить безвозвратно?"
            }) }, text = {
                if (edit) OutlinedTextField(name, { name = it }, singleLine = true, label = { Text("Название") })
                else Text(if (dialog == "logout") "Сохраните ключ восстановления перед выходом."
                    else item.name + if (item.folder) " со всем содержимым" else "")
            }, confirmButton = {
                Button({
                    when (dialog) {
                        "folder" -> app.runOp("folder", "name" to name, "parent" to parent)
                        "rename" -> app.runOp("rename", "name" to name, "id" to item.id)
                        "delete" -> app.runOp("delete", "ids" to item.ids)
                        "logout" -> app.runOp("logout")
                    }
                    dialog = ""
                }, enabled = !edit || name.isNotBlank()) { Text(if (edit) "Сохранить" else if (dialog == "logout") "Выйти" else "Удалить") }
            }, dismissButton = { TextButton({ dialog = "" }) { Text("Отмена") } })
    }
}

@Composable
private fun Option(label: String, onClick: () -> Unit) {
    Text(label, Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 24.dp, vertical = 16.dp))
}

@Composable
private fun Transfer(app: DriveApp, job: JSONObject) {
    val status = job.getString("status")
    val done = job.getLong("done")
    val size = job.getLong("size")
    fun control(action: String) { app.runOp("control", "id" to job.id, "action" to action) }
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text((if (job.getBoolean("upload")) "↑ " else "↓ ") + job.name, maxLines = 2)
        LinearProgressIndicator(progress = { done.toFloat() / size.coerceAtLeast(1) }, modifier = Modifier.fillMaxWidth())
        Text(Formatter.formatFileSize(app, done) + " / " + Formatter.formatFileSize(app, size) + " · " +
            when (status) {
                "failed" -> if (job.optString("error") == "MTPROTO_CLUSTER_INVALID")
                    "Смените режим TG WS Proxy и нажмите «Продолжить»" else "Ошибка"
                "waiting" -> if (job.optString("error") == "MTPROTO_CLUSTER_INVALID")
                    "Переподключение к Telegram…" else "Ожидание"
                "paused" -> "Приостановлено"
                "committing" -> "Сохранение"
                "queued" -> "Ожидание"
                else -> Formatter.formatFileSize(app, job.getLong("speed")) + "/с"
            })
        if (status !in listOf("committing", "cancelled")) Row {
            if (status in listOf("paused", "failed", "waiting")) TextButton({ control("resume") }) { Text("Продолжить") }
            else TextButton({ control("pause") }) { Text("Пауза") }
            TextButton({ control("cancel") }) { Text("Отменить") }
        }
    }
}
