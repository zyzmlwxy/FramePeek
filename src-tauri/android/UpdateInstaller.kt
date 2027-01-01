package io.github.zyzmlwxy.framepeek

import android.app.Activity
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.content.pm.Signature
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.annotation.Keep
import androidx.core.content.FileProvider
import java.io.File
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit

// Invoked by the native updater after the release digest has been verified.
// Do not expose this entry point as a JavaScript interface or exported activity.
@Keep
@Suppress("DEPRECATION")
object UpdateInstaller {
    private const val INSTALLER = 0
    private const val PERMISSION = 1
    private const val INVALID = 2
    private const val SIGNATURE_MISMATCH = 3
    private const val UNAVAILABLE = 4

    private fun PackageInfo.code() =
        if (Build.VERSION.SDK_INT >= 28) longVersionCode else versionCode.toLong()

    private fun PackageInfo.signers(): Set<Signature> =
        if (Build.VERSION.SDK_INT >= 28) signingInfo?.apkContentsSigners.orEmpty().toSet()
        else signatures.orEmpty().toSet()

    @JvmStatic
    fun install(activity: Activity, path: String, version: String): Int {
        val apk = File(path).canonicalFile
        if (!apk.isFile || apk.extension != "apk" ||
            apk.parentFile != File(activity.cacheDir.canonicalFile, "updates")) return INVALID

        val pm = activity.packageManager
        val flags = if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES
            else PackageManager.GET_SIGNATURES
        val installed = pm.getPackageInfo(activity.packageName, flags)
        val update = pm.getPackageArchiveInfo(apk.path, flags) ?: return INVALID
        if (update.packageName != activity.packageName || update.versionName != version ||
            update.code() <= installed.code()) return INVALID
        val signers = installed.signers()
        if (signers.isEmpty() || signers != update.signers()) return SIGNATURE_MISMATCH

        val prompt = FutureTask {
            if (activity.isFinishing || activity.isDestroyed) return@FutureTask UNAVAILABLE
            if (Build.VERSION.SDK_INT >= 26 && !pm.canRequestPackageInstalls()) {
                activity.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.fromParts("package", activity.packageName, null)))
                PERMISSION
            } else {
                val uri = FileProvider.getUriForFile(activity, activity.packageName + ".fileprovider", apk)
                activity.startActivity(Intent(Intent.ACTION_VIEW)
                    .setDataAndType(uri, "application/vnd.android.package-archive")
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
                INSTALLER
            }
        }
        activity.runOnUiThread(prompt)
        return try {
            prompt.get(10, TimeUnit.SECONDS)
        } finally {
            prompt.cancel(false)
        }
    }
}
