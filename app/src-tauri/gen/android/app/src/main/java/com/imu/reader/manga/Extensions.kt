package com.imu.reader.manga

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import dalvik.system.DelegateLastClassLoader
import eu.kanade.tachiyomi.network.GET
import eu.kanade.tachiyomi.network.NetworkHelper
import eu.kanade.tachiyomi.source.Source
import eu.kanade.tachiyomi.source.SourceFactory
import kotlinx.serialization.json.Json
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.Serializable
import kotlinx.serialization.protobuf.ProtoBuf
import kotlinx.serialization.protobuf.ProtoNumber
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.contentOrNull
import java.io.File
import java.net.URLDecoder
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap

/**
 * Mihon-style extensions, loaded the way Mihon and Foldchiyomi load them
 * (eu.kanade.tachiyomi.extension.util.ExtensionLoader, Apache-2.0): an extension is an APK with the
 * `tachiyomi.extension` feature whose metadata names its Source / SourceFactory classes, loaded
 * through a delegate-last class loader over the APK so its own libraries win over ours.
 * They are installed privately (copied into the app, read-only), never as system packages.
 */
class Extensions(private val ctx: Context, private val store: Store, private val network: NetworkHelper) {

    class Installed(val pkg: String, val name: String, val lang: String, val versionName: String, val versionCode: Long, val sources: List<Source>)

    /** key: SHA-256 of the key the repo signs with, when it says (protobuf stores do; legacy ones in repo.json). */
    class Available(val pkg: String, val name: String, val lang: String, val versionName: String, val versionCode: Long, val apkUrl: String, val iconUrl: String, val repo: String, val key: String?)

    private val dir = File(ctx.filesDir, "exts").apply { mkdirs() }
    val installed = ConcurrentHashMap<String, Installed>()
    val sources = ConcurrentHashMap<Long, Source>()
    private val json = Json { ignoreUnknownKeys = true }
    @Volatile private var available: List<Available> = emptyList()
    val repoNames = ConcurrentHashMap<String, String>()

    fun loadAll() {
        dir.listFiles { f -> f.name.endsWith(".apk") }?.forEach { apk ->
            runCatching { load(apk) }.onFailure { Log.w(TAG, "can't load ${apk.name}", it) }
        }
    }

    private fun load(apk: File) {
        val pm = ctx.packageManager
        @Suppress("DEPRECATION")
        val flags = PackageManager.GET_META_DATA or PackageManager.GET_CONFIGURATIONS
        val info = pm.getPackageArchiveInfo(apk.path, flags) ?: error("not an APK")
        require(info.reqFeatures.orEmpty().any { it.name == "tachiyomi.extension" }) { "not a Mihon extension" }
        val app = info.applicationInfo ?: error("no application info")
        app.sourceDir = apk.path
        app.publicSourceDir = apk.path
        val meta = app.metaData ?: error("no metadata")
        val versionName = info.versionName.orEmpty()
        val lib = meta.getFloat("tachiyomix.extensionLib").takeIf { it != 0f }?.toString()?.toDouble()
            ?: versionName.substringBeforeLast('.').toDoubleOrNull()
        require(lib != null && lib in 1.4..1.6) { "extension lib $lib isn't supported (1.4 to 1.6 are)" }
        val loader = DelegateLastClassLoader(apk.path, null, ctx.classLoader)
        val classes = meta.getString("tachiyomi.extension.class").orEmpty().split(";").map { it.trim() }.filter { it.isNotEmpty() }
            .map { if (it.startsWith(".")) info.packageName + it else it }
        val list = classes.flatMap {
            when (val o = Class.forName(it, false, loader).getDeclaredConstructor().newInstance()) {
                is Source -> listOf(o)
                is SourceFactory -> o.createSources()
                else -> error("unknown source class ${o.javaClass}")
            }
        }
        val name = (meta.getString("tachiyomix.name") ?: pm.getApplicationLabel(app).toString()).substringAfter("Tachiyomi: ")
        val langs = list.map { it.lang }.toSet()
        val ext = Installed(info.packageName, name, langs.singleOrNull() ?: "all", versionName, versionCode(info), list)
        installed[ext.pkg]?.sources?.forEach { sources.remove(it.id) }
        installed[ext.pkg] = ext
        list.forEach { sources[it.id] = it }
    }

    @Suppress("DEPRECATION")
    private fun versionCode(info: android.content.pm.PackageInfo) =
        if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()

    /** A repo URL may be wrapped by Imu's NSFW filter (sfw.rs); APKs and repo.json live next to the real index. */
    private fun upstream(indexUrl: String): String {
        val i = indexUrl.indexOf("/sfw?url=")
        return if (i < 0) indexUrl else URLDecoder.decode(indexUrl.substring(i + 9), "UTF-8")
    }

    private fun base(indexUrl: String) = upstream(indexUrl).substringBeforeLast('/') + "/"

    private fun fetch(url: String): ByteArray = network.client.newCall(GET(url)).execute().use {
        check(it.isSuccessful) { "HTTP ${it.code} from $url" }
        val b = it.body.bytes()
        // An index may be served gzipped as a file, not just as a transfer encoding.
        if (b.size > 2 && b[0] == 0x1f.toByte() && b[1] == 0x8b.toByte()) java.util.zip.GZIPInputStream(b.inputStream()).readBytes() else b
    }

    /** Every repo's index (the filtered one, if wrapped). A repo that fails is left out. */
    fun refresh(): List<Available> {
        val repos = store.read { repos.toList() }
        available = repos.flatMap { repo ->
            runCatching { read(repo) }.onFailure { Log.w(TAG, "repo $repo", it) }.getOrDefault(emptyList())
        }
        return available
    }

    /**
     * The two index formats Mihon reads (mihon.data.extension.service.ExtensionStoreService):
     * a legacy `index.min.json` list (APKs and icons beside it, key in repo.json), or a store
     * (`index.pb` protobuf, or the same as JSON) that names its signing key and full URLs.
     */
    @OptIn(ExperimentalSerializationApi::class)
    private fun read(repo: String): List<Available> {
        val bytes = fetch(repo)
        if (bytes.firstOrNull() == '['.code.toByte()) {
            val key = meta(repo)?.str("signingKeyFingerprint")
            return json.parseToJsonElement(bytes.decodeToString()).jsonArray.map { e ->
                val o = e.jsonObject
                val pkg = o.str("pkg")!!
                Available(
                    pkg = pkg,
                    name = o.str("name")!!.substringAfter("Tachiyomi: "),
                    lang = o.str("lang") ?: "all",
                    versionName = o.str("version") ?: "",
                    versionCode = o["code"]?.jsonPrimitive?.int?.toLong() ?: 0,
                    apkUrl = base(repo) + "apk/" + o.str("apk")!!,
                    iconUrl = base(repo) + "icon/$pkg.png",
                    repo = repo,
                    key = key,
                )
            }
        }
        val st = if (bytes.firstOrNull() == '{'.code.toByte()) json.decodeFromString<ProtoStore>(bytes.decodeToString())
        else ProtoBuf.decodeFromByteArray(ProtoStore.serializer(), bytes)
        repoNames[repo] = st.name
        val list = st.extensionList ?: st.extensionListUrl?.let { u ->
            val b = fetch(u)
            if (b.firstOrNull() == '{'.code.toByte()) json.decodeFromString<ProtoList>(b.decodeToString())
            else ProtoBuf.decodeFromByteArray(ProtoList.serializer(), b)
        } ?: return emptyList()
        val resolve = { u: String -> java.net.URI(upstream(repo)).resolve(u).toString() }
        return list.extensions.map { e ->
            val langs = e.sources.map { it.language }.toSet()
            Available(e.packageName, e.name.substringAfter("Tachiyomi: "), langs.singleOrNull() ?: "all", e.versionName,
                e.versionCode, resolve(e.resources.apkUrl), resolve(e.resources.iconUrl), repo, st.signingKey.takeIf { it.isNotEmpty() })
        }
    }

    fun repoName(repo: String): String = repoNames.getOrPut(repo) {
        runCatching { runCatching { read(repo) }; repoNames[repo] ?: meta(repo)?.str("name") }.getOrNull() ?: upstream(repo).substringAfter("://").substringBefore('/')
    }

    private fun meta(repo: String): JsonObject? =
        runCatching { json.parseToJsonElement(fetch(base(repo) + "repo.json").decodeToString()).jsonObject["meta"]?.jsonObject }.getOrNull()

    fun install(pkg: String) {
        val a = (available.takeIf { l -> l.any { it.pkg == pkg } } ?: refresh()).firstOrNull { it.pkg == pkg }
            ?: error("$pkg isn't in any of your repos")
        val tmp = File(ctx.cacheDir, "$pkg.apk")
        network.client.newCall(GET(a.apkUrl)).execute().use { r ->
            check(r.isSuccessful) { "HTTP ${r.code} downloading $pkg" }
            tmp.outputStream().use { r.body.byteStream().copyTo(it) }
        }
        try {
            // The APK must be signed by the repo's key (its repo.json says which), and an update by
            // the key it was first installed with.
            val key = signingKey(tmp) ?: error("$pkg isn't signed")
            val repoKey = a.key
            if (repoKey != null) check(repoKey.equals(key, ignoreCase = true)) { "$pkg isn't signed by its repo's key" }
            store.read { trusted[pkg] }?.let { check(it == key) { "$pkg is signed with a different key than before" } }
            val target = File(dir, "$pkg.apk")
            target.delete()
            tmp.copyTo(target)
            target.setReadOnly() // Android 14+ refuses to load writable code
            load(target)
            store.edit { trusted[pkg] = key }
        } finally {
            tmp.delete()
        }
    }

    fun uninstall(pkg: String) {
        installed.remove(pkg)?.sources?.forEach { sources.remove(it.id) }
        File(dir, "$pkg.apk").delete()
        store.edit { trusted.remove(pkg) }
    }

    /** SHA-256 of the APK's signing certificate, as Mihon repos publish it (lowercase hex). */
    @Suppress("DEPRECATION")
    private fun signingKey(apk: File): String? {
        val pm = ctx.packageManager
        val sig = if (Build.VERSION.SDK_INT >= 28) {
            pm.getPackageArchiveInfo(apk.path, PackageManager.GET_SIGNING_CERTIFICATES)?.signingInfo?.apkContentsSigners?.firstOrNull()
        } else {
            pm.getPackageArchiveInfo(apk.path, PackageManager.GET_SIGNATURES)?.signatures?.firstOrNull()
        } ?: return null
        return MessageDigest.getInstance("SHA-256").digest(sig.toByteArray()).joinToString("") { "%02x".format(it) }
    }

    fun list(): List<Available> = available

    private fun JsonObject.str(k: String) = this[k]?.jsonPrimitive?.contentOrNull

    // Mihon's store index (mihon.data.extension.model.NetworkExtensionStore, Apache-2.0), the parts Imu reads.
    @Serializable
    private class ProtoStore(
        @ProtoNumber(1) val name: String = "",
        @ProtoNumber(3) val signingKey: String = "",
        @ProtoNumber(101) val extensionList: ProtoList? = null,
        @ProtoNumber(102) val extensionListUrl: String? = null,
    )

    @Serializable
    private class ProtoList(@ProtoNumber(1) val extensions: List<ProtoExt> = emptyList())

    @Serializable
    private class ProtoExt(
        @ProtoNumber(1) val name: String = "",
        @ProtoNumber(2) val packageName: String = "",
        @ProtoNumber(3) val resources: ProtoRes = ProtoRes(),
        @ProtoNumber(5) val versionCode: Long = 0,
        @ProtoNumber(6) val versionName: String = "",
        @ProtoNumber(8) val sources: List<ProtoSource> = emptyList(),
    )

    @Serializable
    private class ProtoRes(@ProtoNumber(1) val apkUrl: String = "", @ProtoNumber(2) val iconUrl: String = "")

    @Serializable
    private class ProtoSource(@ProtoNumber(3) val language: String = "")

    companion object { const val TAG = "ImuManga" }
}
