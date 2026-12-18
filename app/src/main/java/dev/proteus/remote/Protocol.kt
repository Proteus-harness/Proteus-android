package dev.proteus.remote

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.double
import kotlinx.serialization.json.int
import kotlinx.serialization.json.long
import kotlinx.serialization.json.put
import java.util.UUID

const val ALPN = "proteus/remote/1"
const val MAX_REQUEST = 64 * 1024
const val MAX_LINE = 4 * 1024 * 1024
const val MAX_TEXT = 32_000

data class ChatSummary(
    val id: String, val title: String, val workspace: String,
    val running: Boolean, val pending: Int, val updated: Long,
    val project: String? = null, val hue: Int? = null,
)

// Admission includes the optional project features. A later list poll only refreshes rows.
internal data class DirectoryReply(
    val chats: List<ChatSummary>, val supportsFolders: Boolean, val supportsCreateProject: Boolean,
)

data class ChatState(
    val chat: String, val title: String, val runId: String?, val messages: List<Message>,
    val requests: List<Pending>, val truncated: Boolean,
    val older: HistoryCursor? = null,
)

data class HistoryCursor(val watch: UUID, val epoch: UUID, val before: Long) {
    fun sameView(other: HistoryCursor?) = other != null && watch == other.watch && epoch == other.epoch
}

internal data class HistoryPage(val messages: List<Message>, val older: HistoryCursor?, val clipped: Boolean)

data class Message(
    val id: String, val role: String, val text: String, val streaming: Boolean,
    val timestampMs: Long? = null, val toolName: String? = null, val toolStatus: String? = null,
    val toolLayout: ToolLayout? = null,
    val turn: TurnInfo? = null,
)

// A server-identified end, not a local estimate from connection speed.
data class TurnInfo(val tps: Double? = null, val model: String? = null)

data class ToolLayout(
    val chain: String? = null, val parent: String? = null,
    val calls: Int? = null, val patch: Pair<Int, Int>? = null, val lines: Int? = null,
    val watch: String? = null,
)

data class ToolDetail(val subject: String, val output: String, val truncated: Boolean)
data class ProjectFolderRef(val id: String, val name: String, val subtitle: String? = null)
data class ProjectFolders(
    val current: ProjectFolderRef?, val folders: List<ProjectFolderRef>, val truncated: Boolean,
)

// Shared by the picker and ClientSession. Keep in sync with Desktop valid_folder_name.
internal fun validFolderName(name: String): Boolean =
    name.isNotEmpty() && name == name.trim() && !name.startsWith('.') &&
        name.codePointCount(0, name.length) <= 128 && name.encodeToByteArray().size <= 255 &&
        name.none { it.isISOControl() || it == '/' || it.code == 92 ||
            it.code in 0x202a..0x202e || it.code in 0x2066..0x2069 }

sealed class Pending {
    abstract val id: String
    abstract val title: String

    data class Approval(override val id: String, override val title: String, val detail: String) : Pending()
    data class Input(override val id: String, override val title: String, val questions: List<Question>) : Pending()
    data class OnDesktop(override val id: String, override val title: String) : Pending()
}

data class Question(
    val id: String, val header: String, val question: String, val multiple: Boolean,
    val other: Boolean, val options: List<Choice>,
) {
    val allowsText get() = other || options.isEmpty()
}

data class Choice(val label: String, val description: String)

data class SessionOption(
    val value: String, val name: String, val description: String?, val group: String? = null,
)
data class SessionSetting(
    val id: String,
    val name: String,
    val value: String,
    val options: List<SessionOption>,
) {
    val selectedName get() = options.firstOrNull { it.value == value }?.name ?: name
}

private val phoneSettings = setOf("model", "reasoning_effort")

class ServerError(val code: String) : Exception() {
    val description: String get() = when (code) {
        "unauthorized" -> "Доступ не подтверждён. Проверьте подключённые устройства на компьютере."
        "expired" -> "Код истёк или уже использован. Получите новый код на компьютере."
        "invalid" -> "Проверьте данные и повторите попытку."
        "invalid_folder_name" -> "Укажите имя папки без пути и точки в начале."
        "folder_exists" -> "Такое имя уже занято."
        "folder_creation_failed" -> "Не удалось создать папку. Проверьте права на запись."
        "folder_created" -> "Папка создана, но чат не открылся. Выберите папку ещё раз."
        "not_found" -> "Чат или запрос больше не доступен."
        "busy" -> "В этом чате уже выполняется задача."
        "stale" -> "Состояние чата изменилось. Проверьте последние сообщения."
        "unavailable" -> "Компьютер временно недоступен."
        "persistence" -> "Не удалось сохранить привязку на компьютере. Проверьте доступ к папке phones на ПК и повторите попытку."
        "attachment" -> "Не удалось сохранить вложение в папке проекта на компьютере."
        "unsupported" -> "Версии Proteus несовместимы. Обновите приложения."
        "too_large" -> "Слишком много данных. Сократите текст или откройте чат на компьютере."
        else -> "Компьютер отклонил запрос."
    }
}

class ProtocolError : Exception()

object Request {
    private fun build(op: String, mutation: Boolean = false, fields: JsonObjectBuilder.() -> Unit = {}) =
        buildJsonObject {
            put("op", op)
            if (mutation) put("id", UUID.randomUUID().toString())
            fields()
        }

    fun pair(code: String, name: String) = build("pair") {
        put("code", code)
        put("name", name)
    }
    fun list() = build("list")
    fun folders(parent: String?) = build("folders") {
        if (parent != null) put("parent", UUID.fromString(parent).toString())
    }
    fun createProject(parent: String, name: String) = build("create_project", true) {
        put("parent", UUID.fromString(parent).toString())
        put("name", name)
    }

    fun toolDetail(chat: String, watch: String, row: String) = build("tool_detail") {
        put("chat", chat)
        put("watch", UUID.fromString(watch).toString())
        put("row", row)
    }

    fun create(project: String? = null) = build("new", true) {
        if (project != null) put("project", UUID.fromString(project).toString())
    }
    fun history(chat: String, cursor: HistoryCursor) = build("history") {
        put("chat", chat)
        put("cursor", buildJsonObject {
            put("watch", cursor.watch.toString())
            put("epoch", cursor.epoch.toString())
            put("before", cursor.before)
        })
    }

    fun watch(chat: String) = build("watch") { put("chat", chat) }
    fun options(chat: String) = build("options") { put("chat", chat) }
    fun setOption(chat: String, setting: String, value: String) = build("set_option", true) {
        if (setting !in phoneSettings) throw ServerError("invalid")
        put("chat", chat)
        put("setting", setting)
        put("value", value)
    }
    fun forget() = build("forget")
    fun send(chat: String, text: String): JsonObject {
        if (text.isBlank()) throw ServerError("invalid")
        if (text.encodeToByteArray().size > MAX_TEXT) throw ServerError("too_large")
        return build("send", true) {
            put("chat", chat)
            put("text", text)
        }
    }

    // The JSON limit applies to the header alone. Never pass binary data
    // through Json, Base64 or a String, even for photo-only messages.
    internal fun sendFiles(chat: String, text: String, files: List<DraftFile>): ByteArray {
        if (files.size !in 1..MAX_FILES) throw ServerError("invalid")
        if (text.encodeToByteArray().size > MAX_TEXT ||
            files.sumOf { if (it.meta.image) it.meta.size else 0 } > MAX_PHOTOS_BYTES
        ) throw ServerError("too_large")
        val header = encode(build("send_files", true) {
            put("chat", chat)
            put("text", text)
            put("files", JsonArray(files.map { file ->
                buildJsonObject {
                    put("name", file.meta.name)
                    put("kind", if (file.meta.image) "image" else "file")
                    put("size", file.meta.size)
                }
            }))
        })
        val bytes = ByteArray(header.size + 1 + files.sumOf { it.meta.size })
        header.copyInto(bytes)
        bytes[header.size] = '\n'.code.toByte()
        var offset = header.size + 1
        for (file in files) {
            file.bytes.copyInto(bytes, offset)
            offset += file.meta.size
        }
        return bytes
    }

    fun cancel(chat: String, run: String) = build("cancel", true) {
        put("chat", chat)
        put("run_id", run)
    }

    fun approve(chat: String, request: String, approved: Boolean) = build("approve", true) {
        put("chat", chat)
        put("request_id", request)
        put("approved", approved)
    }

    fun answer(chat: String, request: Pending.Input, answers: Map<String, List<String>>): JsonObject {
        if (answers.keys != request.questions.map { it.id }.toSet()) throw ServerError("invalid")
        return build("answer", true) {
            put("chat", chat)
            put("request_id", request.id)
            put("answers", buildJsonObject {
                request.questions.forEach { q ->
                    val values = answers.getValue(q.id)
                    val custom = values.count { value -> q.options.none { it.label == value } }
                    if (values.isEmpty() || values.any { it.isBlank() } || values.distinct().size != values.size ||
                        (!q.multiple && values.size > 1) || custom > (if (q.allowsText) 1 else 0)
                    ) throw ServerError("invalid")
                    put(q.id, JsonArray(values.map { JsonPrimitive(it) }))
                }
            })
        }
    }

    fun encode(json: JsonObject): ByteArray = json.toString().encodeToByteArray().also {
        if (it.size > MAX_REQUEST) throw ServerError("too_large")
    }
}

object Reply {
    // Never propagate a parser exception containing a fragment of a user's transcript.
    private inline fun <T> parse(block: () -> T): T = try {
        block()
    } catch (error: ServerError) {
        throw error
    } catch (_: Exception) {
        throw ProtocolError()
    }

    private fun JsonObject.string(key: String): String =
        (getValue(key) as JsonPrimitive).also { require(it.isString) }.content

    private fun JsonObject.id(key: String = "id") = string(key).also { require(it.isNotEmpty()) }
    private fun JsonObject.numberOrFlag(key: String) =
        (getValue(key) as JsonPrimitive).also { require(!it.isString && it != JsonNull) }
    private fun JsonObject.flag(key: String) = numberOrFlag(key).boolean
    private fun JsonObject.rows(key: String) = (getValue(key) as JsonArray).map { it as JsonObject }

    fun read(line: String): JsonObject = parse {
        val obj = Json.parseToJsonElement(line) as JsonObject
        if (obj.string("type") == "error") throw ServerError(obj.string("code"))
        obj
    }

    fun type(obj: JsonObject) = parse { obj.string("type") }
    fun expect(obj: JsonObject, expected: String) {
        if (type(obj) != expected) throw ProtocolError()
    }

    internal fun directory(obj: JsonObject) = DirectoryReply(
        list(obj), supportsFolders(obj), supportsCreateProject(obj),
    )

    fun supportsCreateProject(obj: JsonObject) = parse {
        obj["create_project"] != null && obj.flag("create_project")
    }

    fun toolDetail(obj: JsonObject, chat: String, watch: String, row: String): ToolDetail = parse {
        expect(obj, "tool_detail")
        require(obj.id("chat") == chat && obj.id("watch") == watch && obj.id("row") == row)
        val detail = obj.getValue("detail") as JsonObject
        ToolDetail(detail.string("subject"), detail.string("output"), detail.flag("truncated")).also {
            require(it.subject.length <= 16384 && it.output.length <= 16384)
        }
    }

    fun supportsFolders(obj: JsonObject) = parse { obj["folders"] != null && obj.flag("folders") }

    fun folders(obj: JsonObject, expected: String?): ProjectFolders = parse {
        expect(obj, "folders")
        fun folder(row: JsonObject) = ProjectFolderRef(
            UUID.fromString(row.id()).toString(), row.id("name"),
            row["subtitle"]?.takeUnless { it == JsonNull }?.let { row.string("subtitle") },
        )
        val current = obj["current"]?.takeUnless { it == JsonNull }?.let { folder(it as JsonObject) }
        require(current?.id == expected)
        val children = obj.rows("folders").map(::folder)
        require(children.distinctBy { it.id }.size == children.size)
        ProjectFolders(current, children, obj.flag("truncated"))
    }

    private fun toolLayout(obj: JsonObject): ToolLayout {
        fun count(key: String) = obj[key]?.let { obj.numberOrFlag(key).long.coerceIn(0, Int.MAX_VALUE.toLong()).toInt() }
        val patch = (obj["patch"] as? JsonArray)?.let {
            require(it.size == 2)
            (it[0] as JsonPrimitive).int to (it[1] as JsonPrimitive).int
        }
        return ToolLayout(
            chain = obj["chain"]?.let { obj.id("chain") }, parent = obj["parent"]?.let { obj.id("parent") },
            calls = count("calls"), lines = count("lines"), patch = patch,
            watch = obj["watch"]?.let { UUID.fromString(obj.id("watch")).toString() },
        )
    }

    fun created(obj: JsonObject): String = parse {
        expect(obj, "created")
        obj.id("chat")
    }

    fun options(obj: JsonObject, chat: String): List<SessionSetting> = parse {
        expect(obj, "options")
        require(obj.id("chat") == chat)
        val settings = obj.rows("settings")
        require(settings.size <= phoneSettings.size)
        settings.map { setting ->
            val id = setting.id()
            require(id in phoneSettings)
            val options = setting.rows("options").map { option ->
                val description = when (option["description"]) {
                    null, JsonNull -> null
                    else -> option.string("description")
                }
                val group = when (option["group"]) {
                    null, JsonNull -> null
                    else -> option.string("group").takeIf { id == "model" && it.isNotBlank() }
                }
                SessionOption(option.string("value"), option.string("name"), description, group)
            }
            require(options.distinctBy { it.value }.size == options.size)
            SessionSetting(id, setting.string("name"), setting.string("value"), options)
        }.also { fields -> require(fields.distinctBy { it.id }.size == fields.size) }
    }

    fun list(obj: JsonObject): List<ChatSummary> = parse {
        expect(obj, "chats")
        obj.rows("chats").map {
            ChatSummary(
                it.id(), it.string("title"), it.string("workspace"), it.flag("running"),
                it.numberOrFlag("pending").int, it.numberOrFlag("updated_at_ms").long,
                project = if ("project" in it) UUID.fromString(it.id("project")).toString() else null,
                hue = if ("hue" in it) it.numberOrFlag("hue").int.also { angle -> require(angle in 0..359) } else null,
            )
        }.also { rows -> require(rows.distinctBy { it.id }.size == rows.size) }
    }

    fun state(obj: JsonObject, chat: String): ChatState = parse {
        expect(obj, "state")
        require(obj.id("chat") == chat)
        ChatState(
            chat, obj.string("title"),
            if (obj.getValue("run_id") == JsonNull) null else obj.id("run_id"),
            obj.messages(),
            obj.rows("requests").map { request(it) }
                .also { rows -> require(rows.distinctBy { it.id }.size == rows.size) },
            obj.flag("truncated"), obj.cursor("older"),
        )
    }

    private fun JsonObject.cursor(key: String) = get(key)?.let {
        val cursor = it as JsonObject
        fun uuid(name: String) = UUID.fromString(cursor.id(name)).also { id ->
            require(id != UUID(0, 0) && id.toString() == cursor.id(name))
        }
        HistoryCursor(uuid("watch"), uuid("epoch"), cursor.numberOrFlag("before").long.also { n -> require(n > 0) })
    }

    internal fun history(obj: JsonObject, chat: String, cursor: HistoryCursor): HistoryPage = parse {
        expect(obj, "history")
        require(obj.id("chat") == chat && obj.cursor("cursor") == cursor)
        val page = obj.getValue("page") as JsonObject
        val next = page.cursor("older")
        require(next == null || cursor.sameView(next) && next.before < cursor.before)
        val messages = page.messages()
        require(messages.size <= cursor.before - (next?.before ?: 0L))
        require(messages.distinctBy { it.id }.size == messages.size)
        HistoryPage(messages, next, page.flag("clipped"))
    }

    private fun JsonObject.messages(): List<Message> {
        val messages = rows("messages")
        require(messages.size <= 100)
        return messages.map { row ->
            Message(
                row.id(), row.string("role"), row.string("text"), row.flag("streaming"),
                timestampMs = row["timestamp_ms"]?.let { row.numberOrFlag("timestamp_ms").long },
                toolName = row["tool_name"]?.let { row.string("tool_name") },
                toolStatus = row["tool_status"]?.let { row.string("tool_status") },
                toolLayout = (row["tool_layout"] as? JsonObject)?.let(::toolLayout),
                turn = (row["turn"] as? JsonObject)?.let { info ->
                    TurnInfo(
                        info["tps"]?.let { info.numberOrFlag("tps").double.takeIf { it.isFinite() && it >= 0 } },
                        info["model"]?.let { info.string("model").takeIf { it.length <= 256 && it.isNotBlank() } },
                    )
                },
            )
        }
    }

    private fun JsonObject.secret() = listOf("secret", "is_secret").any { containsKey(it) && flag(it) }

    private fun request(obj: JsonObject): Pending {
        val id = obj.id()
        val title = obj.string("title")
        val onDesktop = Pending.OnDesktop(id, title)
        if (obj.secret()) return onDesktop
        return when (obj.string("kind")) {
            "approval" -> Pending.Approval(id, title, obj.string("detail"))
            "input" -> {
                val questions = obj.rows("questions")
                if (questions.isEmpty() || questions.any { it.secret() }) return onDesktop
                val parsed = questions.map { q ->
                    Question(
                        q.id(), q.string("header"), q.string("question"), q.flag("multi_select"),
                        q.flag("is_other"), q.rows("options").map { Choice(it.id("label"), it.string("description")) },
                    )
                }
                require(parsed.distinctBy { it.id }.size == parsed.size)
                Pending.Input(id, title, parsed)
            }
            else -> onDesktop
        }
    }
}
