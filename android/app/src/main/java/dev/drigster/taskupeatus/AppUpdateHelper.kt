package dev.drigster.taskupeatus

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.core.content.IntentCompat
import java.io.File

/**
 * Installs an update the Rust side downloaded, through Android's package installer.
 *
 * Android asks the user to confirm the install, and first to allow installs from this app
 * if they haven't. Only builds with the `self-update` feature call this, and only those
 * declare the `REQUEST_INSTALL_PACKAGES` permission it needs.
 */
object AppUpdateHelper {
    init {
        try {
            System.loadLibrary("tasku_peatus")
        } catch (_: UnsatisfiedLinkError) {
        }
    }

    /** Tells the Rust side how an install ended, when it didn't replace the app. */
    @JvmStatic
    external fun onInstallStatus(status: Int, message: String?)

    /** Tells the Rust side what Android reports about the install session as it runs. */
    @JvmStatic
    external fun onInstallSessionEvent(active: Boolean, progress: Float)

    /** Whether the user has allowed this app to install updates. */
    @JvmStatic
    fun canInstallUpdates(context: Context): Boolean =
        context.packageManager.canRequestPackageInstalls()

    /** Opens Android's screen where the user allows this app to install updates. */
    @JvmStatic
    fun openInstallPermissionSettings(context: Context) {
        val intent = Intent(
            Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
            Uri.parse("package:${context.packageName}")
        ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(intent)
    }

    /** Copies the APK at [path] into an install session and commits it. */
    @JvmStatic
    fun installApk(context: Context, path: String) {
        val file = File(path)
        val installer = context.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
        params.setAppPackageName(context.packageName)
        params.setSize(file.length())

        val sessionId = installer.createSession(params)
        watchSession(installer, sessionId)
        try {
            installer.openSession(sessionId).use { session ->
                file.inputStream().use { input ->
                    session.openWrite("base.apk", 0, file.length()).use { output ->
                        input.copyTo(output)
                        session.fsync(output)
                    }
                }
                // Mutable, so the installer can add the status to it.
                val status = PendingIntent.getBroadcast(
                    context,
                    sessionId,
                    Intent(context, UpdateInstallReceiver::class.java),
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE
                )
                session.commit(status.intentSender)
            }
        } catch (e: Exception) {
            installer.abandonSession(sessionId)
            throw e
        }
    }

    /** Passes on the session's activity and progress until it finishes. */
    private fun watchSession(installer: PackageInstaller, sessionId: Int) {
        val callback = object : PackageInstaller.SessionCallback() {
            override fun onCreated(id: Int) {}
            override fun onBadgingChanged(id: Int) {}
            override fun onActiveChanged(id: Int, active: Boolean) {
                if (id == sessionId) report(installer, id)
            }
            override fun onProgressChanged(id: Int, progress: Float) {
                if (id == sessionId) report(installer, id)
            }
            override fun onFinished(id: Int, success: Boolean) {
                if (id == sessionId) installer.unregisterSessionCallback(this)
            }
        }
        installer.registerSessionCallback(callback, Handler(Looper.getMainLooper()))
    }

    private fun report(installer: PackageInstaller, sessionId: Int) {
        val info = installer.getSessionInfo(sessionId) ?: return
        onInstallSessionEvent(info.isActive, info.progress)
    }
}

/** Receives the install session's status from Android's package installer. */
class UpdateInstallReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val confirm = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java)
                if (confirm == null) {
                    AppUpdateHelper.onInstallStatus(PackageInstaller.STATUS_FAILURE, "No confirmation screen")
                    return
                }
                confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                context.startActivity(confirm)
            }
            // The new version replaces the app, which closes. Android doesn't let it
            // reopen itself from the background, so the prompt asks the user to.
            PackageInstaller.STATUS_SUCCESS -> {}
            else -> AppUpdateHelper.onInstallStatus(
                status,
                intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
            )
        }
    }
}
