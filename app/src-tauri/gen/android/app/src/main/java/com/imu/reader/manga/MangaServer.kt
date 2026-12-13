package com.imu.reader.manga

import android.app.Application
import android.util.Log
import android.webkit.CookieManager
import eu.kanade.tachiyomi.network.GET
import eu.kanade.tachiyomi.network.JavaScriptEngine
import eu.kanade.tachiyomi.network.NetworkHelper
import eu.kanade.tachiyomi.source.CatalogueSource
import eu.kanade.tachiyomi.source.model.Page
import eu.kanade.tachiyomi.source.model.SChapter
import eu.kanade.tachiyomi.source.model.SManga
import eu.kanade.tachiyomi.source.online.HttpSource
import fi.iki.elonen.NanoHTTPD
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import kotlinx.serialization.json.putJsonObject
import uy.kohesive.injekt.Injekt
import uy.kohesive.injekt.api.addSingleton
import java.io.File
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.concurrent.ConcurrentHashMap
import kotlin.concurrent.thread

/**
 * Imu's manga backend on Android: what Suwayomi-Server is on desktop, answering the calls in
 * app/src/lib/api.js (by name, as JSON) on 127.0.0.1. Every request carries a random per-launch
 * token, so other apps on the phone can't drive it.
 */
class MangaServer private constructor(app: Application) : NanoHTTPD("127.0.0.1", 0) {

    val token: String = ByteArray(24).also { SecureRandom().nextBytes(it) }.joinToString("") { "%02x".format(it) }
    private val network = NetworkHelper(app)
    private val store = Store(File(app.filesDir, "manga.json"))
    private val exts = Extensions(app, store, network)
    private val pageCache = ConcurrentHashMap<Int, List<Page>>()
    private val base get() = "http://127.0.0.1:$listeningPort"

    init {
        // What extensions take from Mihon's dependency injection.
        Injekt.addSingleton<Application>(app)
        Injekt.addSingleton(network)
        Injekt.addSingleton(Json { ignoreUnknownKeys = true; explicitNulls = false })
        Injekt.addSingleton(JavaScriptEngine(app))
        exts.loadAll()
        start(SOCKET_READ_TIMEOUT, true)
    }

    override fun serve(s: IHTTPSession): Response {
        val sent = s.parameters["t"]?.firstOrNull().orEmpty()
        if (!MessageDigest.isEqual(sent.toByteArray(), token.toByteArray())) return text(Response.Status.FORBIDDEN, "bad token")
        val parts = s.uri.trim('/').split('/')
        return try {
            when (parts.getOrNull(0)) {
                "rpc" -> {
                    val body = HashMap<String, String>().also { s.parseBody(it) }["postData"] ?: "[]"
                    val args = Json.parseToJsonElement(body).jsonArray
                    val out = runBlocking { rpc(parts[1], args) }
                    cors(newFixedLengthResponse(Response.Status.OK, "application/json", out.toString()))
                }
                "thumb" -> runBlocking { thumbnail(parts[1].toInt()) }
                "page" -> runBlocking { page(parts[1].toInt(), parts[2].toInt()) }
                else -> text(Response.Status.NOT_FOUND, "no such path")
            }
        } catch (e: Throwable) {
            Log.w(Extensions.TAG, "${s.uri} failed", e)
            text(Response.Status.INTERNAL_ERROR, e.message ?: e.javaClass.simpleName)
        }
    }

    private fun cors(r: Response) = r.apply { addHeader("Access-Control-Allow-Origin", "*") }
    private fun text(st: Response.Status, msg: String) = cors(newFixedLengthResponse(st, "text/plain", msg))

    // ---- the calls api.js makes ----

    private suspend fun rpc(name: String, a: JsonArray): JsonElement {
        fun int(i: Int) = a[i].jsonPrimitive.int
        fun str(i: Int) = a.getOrNull(i)?.jsonPrimitive?.contentOrNull
        return when (name) {
            "ping" -> buildJsonObject { putJsonObject("aboutServer") { put("version", "imu-android") } }
            // Library titles, plus anything opened in the reader, so Recent works as reading history.
            // ponytail: scans chapters per manga; index read manga if the library grows large.
            "library" -> store.read { JsonArray(mangas.filter { m -> m.inLibrary || chapters.any { it.manga == m.id && it.lastReadAt > 0 } }.sortedBy { it.title.lowercase() }.map { card(it) }) }
            "categories" -> store.read { JsonArray(categories.map { cat(it) }) }
            "createCategory" -> store.edit { Category(newId(), str(0)!!).also { categories += it }.let { cat(it) } }
            "setCategories" -> store.edit {
                val m = manga(int(0))
                a.getOrNull(1)?.ints()?.let { m.categories += it }
                a.getOrNull(2)?.ints()?.let { m.categories -= it.toSet() }
                JsonNull
            }
            "updateLibrary" -> {
                val ids = store.read { mangas.filter { it.inLibrary }.map { it.id } }
                thread { ids.forEach { runCatching { runBlocking { refresh(it) } } } }
                JsonNull
            }
            "sources" -> exts.list().ifEmpty { exts.refresh() }.let { avail -> JsonArray(
                exts.sources.values.filterIsInstance<CatalogueSource>().sortedBy { it.name }.map { s ->
                    buildJsonObject {
                        put("id", s.id.toString())
                        put("displayName", s.name)
                        put("lang", s.lang)
                        put("iconUrl", avail.firstOrNull { e -> exts.installed[e.pkg]?.sources?.contains(s) == true }?.iconUrl)
                        put("supportsLatest", s.supportsLatest)
                    }
                },
            ) }
            "browse" -> browse(str(0)!!.toLong(), str(1)!!, int(2), str(3))
            "extensions" -> extensions()
            "stores" -> store.read { repos.toList() }.let { r -> JsonArray(r.map { buildJsonObject { put("indexUrl", it); put("name", exts.repoName(it)) } }) }
            "addStore" -> store.edit { str(0)!!.let { if (it !in repos) repos += it }; JsonNull }
            "removeStore" -> store.edit { repos -= str(0)!!; JsonNull }
            "extension" -> {
                when (str(1)) {
                    "install", "update" -> exts.install(str(0)!!)
                    "uninstall" -> exts.uninstall(str(0)!!)
                }
                JsonNull
            }
            "manga" -> mangaDetails(int(0))
            "refreshManga" -> refresh(int(0)).let { JsonNull }
            "setInLibrary" -> store.edit {
                val m = manga(int(0))
                m.inLibrary = a[1].jsonPrimitive.boolean
                if (m.inLibrary) m.inLibraryAt = System.currentTimeMillis()
                // Removing also drops it from reading history, or Recent would keep showing it.
                // Page positions (lastPageRead) stay.
                else chapters.filter { it.manga == m.id }.forEach { it.lastReadAt = 0 }
                JsonNull
            }
            "pages" -> pages(int(0)).indices.let { r -> JsonArray(r.map { kotlinx.serialization.json.JsonPrimitive("$base/page/${int(0)}/$it?t=$token") }) }
            "updateChapter" -> store.edit {
                val c = chapters.first { it.id == int(0) }
                val p = a[1].jsonObject
                p["isRead"]?.jsonPrimitive?.boolean?.let { c.isRead = it }
                p["isBookmarked"]?.jsonPrimitive?.boolean?.let { c.isBookmarked = it }
                p["lastPageRead"]?.jsonPrimitive?.int?.let { c.lastPageRead = it }
                c.lastReadAt = System.currentTimeMillis()
                JsonNull
            }
            "clearImageCache" -> JsonNull.also { pageCache.clear() }
            "clearCookies" -> JsonNull.also { CookieManager.getInstance().removeAllCookies(null) }
            else -> error("$name isn't available on Android yet")
        }
    }

    private fun JsonElement.ints() = (this as? JsonArray)?.map { it.jsonPrimitive.int }
    private fun Db.manga(id: Int) = mangas.first { it.id == id }
    private fun cat(c: Category) = buildJsonObject { put("id", c.id); put("name", c.name) }
    private fun thumb(m: MangaRec) = m.thumbnail?.let { "$base/thumb/${m.id}?t=$token&v=${it.hashCode()}" }

    private fun Db.card(m: MangaRec) = buildJsonObject {
        val chs = chapters.filter { it.manga == m.id }
        put("id", m.id)
        put("title", m.title)
        put("thumbnailUrl", thumb(m))
        put("inLibrary", m.inLibrary)
        put("unreadCount", chs.count { !it.isRead })
        put("inLibraryAt", m.inLibraryAt.toString())
        val last = chs.filter { it.lastReadAt > 0 }.maxByOrNull { it.lastReadAt }
        if (last == null) put("lastReadChapter", JsonNull)
        else putJsonObject("lastReadChapter") {
            put("lastReadAt", last.lastReadAt.toString())
            put("name", last.name)
            put("chapterNumber", last.number)
        }
        putJsonObject("categories") { putJsonArray("nodes") { m.categories.forEach { add(buildJsonObject { put("id", it) }) } } }
    }

    private fun source(id: Long) = exts.sources[id] ?: error("This manga's extension isn't installed")

    private suspend fun browse(sourceId: Long, type: String, page: Int, query: String?): JsonElement {
        val s = source(sourceId) as? CatalogueSource ?: error("This source can't be browsed")
        val r = when (type) {
            "LATEST" -> s.getLatestUpdates(page)
            "SEARCH" -> s.getSearchManga(page, query.orEmpty(), s.getFilterList())
            else -> s.getPopularManga(page)
        }
        return store.edit {
            buildJsonObject {
                put("hasNextPage", r.hasNextPage)
                put("mangas", JsonArray(r.mangas.map { sm -> card(upsert(sourceId, sm)) }))
            }
        }
    }

    /** The library's record for a source's manga, made on first sight. */
    private fun Db.upsert(sourceId: Long, sm: SManga): MangaRec {
        val m = mangas.firstOrNull { it.source == sourceId && it.url == sm.url }
            ?: MangaRec(newId(), sourceId, sm.url).also { mangas += it }
        if (!m.initialized) {
            m.title = sm.title
            m.thumbnail = sm.thumbnail_url ?: m.thumbnail
        }
        return m
    }

    private fun MangaRec.toSManga() = SManga.create().also {
        it.url = url
        it.title = title
        it.thumbnail_url = thumbnail
        it.author = author
        it.artist = artist
        it.description = description
        it.genre = genre
        it.status = status
        it.initialized = initialized
    }

    private fun ChapterRec.toSChapter() = SChapter.create().also {
        it.url = url
        it.name = name
        it.chapter_number = number
        it.scanlator = scanlator
        it.date_upload = uploadDate
    }

    private suspend fun refresh(id: Int) {
        val (m, old) = store.read { manga(id).toSManga() to chapters.filter { it.manga == id }.map { it.toSChapter() } }
        val up = source(store.read { manga(id).source }).getMangaUpdate(m, old, fetchDetails = true, fetchChapters = true)
        store.edit {
            val rec = manga(id)
            val d = up.manga
            rec.title = d.title.ifEmpty { rec.title }
            rec.thumbnail = d.thumbnail_url ?: rec.thumbnail
            rec.author = d.author
            rec.artist = d.artist
            rec.description = d.description
            rec.genre = d.genre
            rec.status = d.status
            rec.initialized = true
            // Sources list newest first; read state carries over by chapter URL.
            val had = chapters.filter { it.manga == id }.associateBy { it.url }
            chapters.removeAll { it.manga == id }
            up.chapters.forEachIndexed { i, sc ->
                val c = had[sc.url] ?: ChapterRec(newId(), id, sc.url)
                c.name = sc.name
                c.number = sc.chapter_number
                c.scanlator = sc.scanlator
                c.uploadDate = sc.date_upload
                c.sourceOrder = up.chapters.size - i
                chapters += c
            }
        }
    }

    private fun mangaDetails(id: Int): JsonElement = store.read {
        val m = manga(id)
        val s = exts.sources[m.source]
        buildJsonObject {
            put("id", m.id)
            put("title", m.title)
            put("author", m.author)
            put("artist", m.artist)
            put("description", m.description)
            putJsonArray("genre") { m.genre?.split(",")?.map { it.trim() }?.filter { it.isNotEmpty() }?.forEach { add(kotlinx.serialization.json.JsonPrimitive(it)) } }
            put("status", STATUS.getOrElse(m.status) { "UNKNOWN" })
            put("thumbnailUrl", thumb(m))
            put("inLibrary", m.inLibrary)
            put("initialized", m.initialized)
            put("realUrl", runCatching { (s as? HttpSource)?.getMangaUrl(m.toSManga()) }.getOrNull())
            putJsonObject("source") { put("displayName", s?.name ?: "Not installed") }
            putJsonObject("chapters") {
                put("nodes", JsonArray(chapters.filter { it.manga == id }.sortedByDescending { it.sourceOrder }.map { c ->
                    buildJsonObject {
                        put("id", c.id)
                        put("name", c.name)
                        put("chapterNumber", c.number)
                        put("scanlator", c.scanlator)
                        put("uploadDate", c.uploadDate.toString())
                        put("isRead", c.isRead)
                        put("lastPageRead", c.lastPageRead)
                        put("pageCount", c.pageCount)
                        put("sourceOrder", c.sourceOrder)
                    }
                }))
            }
        }
    }

    private suspend fun pages(chapterId: Int): List<Page> {
        pageCache[chapterId]?.let { return it }
        val (sourceId, ch) = store.read { chapters.first { it.id == chapterId }.let { c -> manga(c.manga).source to c.toSChapter() } }
        val list = source(sourceId).getPageList(ch)
        store.edit { chapters.first { it.id == chapterId }.pageCount = list.size }
        pageCache[chapterId] = list
        return list
    }

    private suspend fun page(chapterId: Int, index: Int): Response {
        val sourceId = store.read { manga(chapters.first { it.id == chapterId }.manga).source }
        val s = source(sourceId) as? HttpSource ?: error("Not a web source")
        val p = pages(chapterId)[index]
        if (p.imageUrl.isNullOrEmpty()) p.imageUrl = s.getImageUrl(p)
        return image(s.getImage(p))
    }

    private suspend fun thumbnail(id: Int): Response {
        val m = store.read { manga(id) }
        val s = source(m.source) as? HttpSource ?: error("Not a web source")
        return image(s.client.newCall(GET(m.thumbnail ?: error("no cover"), s.headers)).execute())
    }

    private fun image(r: okhttp3.Response): Response {
        if (!r.isSuccessful) {
            r.close()
            return text(Response.Status.lookup(r.code) ?: Response.Status.INTERNAL_ERROR, "HTTP ${r.code}")
        }
        val type = r.header("Content-Type") ?: "image/jpeg"
        return cors(newChunkedResponse(Response.Status.OK, type, r.body.byteStream())).apply {
            addHeader("Cache-Control", "max-age=86400")
        }
    }

    private fun extensions(): JsonElement {
        val avail = exts.refresh()
        val rows = avail.groupBy { it.pkg }.map { (pkg, l) ->
            val a = l.maxBy { it.versionCode }
            val i = exts.installed[pkg]
            buildJsonObject {
                put("pkgName", pkg)
                put("name", a.name)
                put("lang", a.lang)
                put("versionName", i?.versionName ?: a.versionName)
                put("iconUrl", a.iconUrl)
                put("isInstalled", i != null)
                put("hasUpdate", i != null && i.versionCode < a.versionCode)
                put("isObsolete", false)
            }
        }
        // Installed but in no repo any more.
        val gone = exts.installed.values.filter { i -> avail.none { it.pkg == i.pkg } }.map { i ->
            buildJsonObject {
                put("pkgName", i.pkg)
                put("name", i.name)
                put("lang", i.lang)
                put("versionName", i.versionName)
                put("iconUrl", JsonNull)
                put("isInstalled", true)
                put("hasUpdate", false)
                put("isObsolete", true)
            }
        }
        return JsonArray(rows + gone)
    }

    companion object {
        private val STATUS = listOf("UNKNOWN", "ONGOING", "COMPLETED", "LICENSED", "PUBLISHING_FINISHED", "CANCELLED", "ON_HIATUS")

        @Volatile private var instance: MangaServer? = null

        /** One per process: the activity can be recreated (folding does), the library can't be opened twice. */
        fun get(app: Application): MangaServer = instance ?: synchronized(this) { instance ?: MangaServer(app).also { instance = it } }
    }
}
