package com.imu.reader.manga

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.io.File

@Serializable
class MangaRec(
    val id: Int,
    val source: Long,
    val url: String,
    var title: String = "",
    var thumbnail: String? = null,
    var author: String? = null,
    var artist: String? = null,
    var description: String? = null,
    var genre: String? = null,
    var status: Int = 0,
    var initialized: Boolean = false,
    var inLibrary: Boolean = false,
    var inLibraryAt: Long = 0,
    var categories: MutableSet<Int> = mutableSetOf(),
)

@Serializable
class ChapterRec(
    val id: Int,
    val manga: Int,
    val url: String,
    var name: String = "",
    var number: Float = -1f,
    var scanlator: String? = null,
    var uploadDate: Long = 0,
    var sourceOrder: Int = 0,
    var isRead: Boolean = false,
    var isBookmarked: Boolean = false,
    var lastPageRead: Int = 0,
    var pageCount: Int = -1,
    var lastReadAt: Long = 0,
)

@Serializable
class Category(val id: Int, var name: String)

@Serializable
class Db(
    var nextId: Int = 1,
    val mangas: MutableList<MangaRec> = mutableListOf(),
    val chapters: MutableList<ChapterRec> = mutableListOf(),
    val categories: MutableList<Category> = mutableListOf(),
    val repos: MutableList<String> = mutableListOf(),
    /** Package name -> SHA-256 of the key it was installed with: updates must match it. */
    val trusted: MutableMap<String, String> = mutableMapOf(),
)

/**
 * The phone's manga library, kept as one JSON file and rewritten on every change.
 * Callers hold the lock (`store.edit { }` / `store.read { }`).
 * ponytail: whole-file JSON, fine for a few thousand chapters; move to SQLite when it isn't.
 */
class Store(private val file: File) {
    private val json = Json { ignoreUnknownKeys = true }
    private val db: Db = runCatching { json.decodeFromString<Db>(file.readText()) }.getOrElse { Db() }

    fun <T> read(f: Db.() -> T): T = synchronized(this) { db.f() }

    fun <T> edit(f: Db.() -> T): T = synchronized(this) {
        val r = db.f()
        // Written beside it, then renamed over it: a crash mid-write never loses the library.
        val tmp = File(file.path + ".tmp")
        tmp.writeText(json.encodeToString(Db.serializer(), db))
        if (!tmp.renameTo(file)) {
            file.delete()
            tmp.renameTo(file)
        }
        r
    }
}

fun Db.newId() = nextId++
