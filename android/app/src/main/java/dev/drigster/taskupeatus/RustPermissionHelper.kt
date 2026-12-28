package dev.drigster.taskupeatus

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings

object RustPermissionHelper {
    init {
        try {
            System.loadLibrary("tasku_peatus")
        } catch (_: UnsatisfiedLinkError) {
        }
    }

    @JvmStatic
    external fun onPermissionResult(callbackPtr: Long, granted: Boolean)

    // Since Android 12, requesting fine location alone is ignored; coarse must be requested with it.
    val LOCATION_PERMISSIONS = arrayOf(
        android.Manifest.permission.ACCESS_FINE_LOCATION,
        android.Manifest.permission.ACCESS_COARSE_LOCATION,
    )

    /** 2 if precise location is allowed, 1 if only approximate, 0 if neither. */
    @JvmStatic
    fun locationPermission(context: Context): Int = when {
        context.checkSelfPermission(android.Manifest.permission.ACCESS_FINE_LOCATION) ==
            PackageManager.PERMISSION_GRANTED -> 2
        context.checkSelfPermission(android.Manifest.permission.ACCESS_COARSE_LOCATION) ==
            PackageManager.PERMISSION_GRANTED -> 1
        else -> 0
    }

    /** Opens the app's page in Android's settings, which lists its permissions. */
    @JvmStatic
    fun openAppSettings(context: Context) {
        val intent = Intent(
            Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
            Uri.parse("package:${context.packageName}")
        ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(intent)
    }

    @JvmStatic
    fun requestLocationPermission(context: Context, callbackPtr: Long) {
        if (LOCATION_PERMISSIONS.any {
                context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED
            }
        ) {
            onPermissionResult(callbackPtr, true)
            return
        }

        val intent = Intent(context, PermissionRequestActivity::class.java)
            .putExtra(PermissionRequestActivity.EXTRA_CALLBACK_PTR, callbackPtr)

        if (context !is android.app.Activity) {
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }

        try {
            context.startActivity(intent)
        } catch (_: ActivityNotFoundException) {
            onPermissionResult(callbackPtr, false)
        } catch (_: SecurityException) {
            onPermissionResult(callbackPtr, false)
        }
    }
}
