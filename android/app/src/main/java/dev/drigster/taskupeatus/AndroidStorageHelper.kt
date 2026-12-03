package dev.drigster.taskupeatus

import android.content.Context

object AndroidStorageHelper {
    @JvmStatic
    fun getCacheDir(context: Context): String = context.cacheDir.absolutePath

    @JvmStatic
    fun getFilesDir(context: Context): String = context.filesDir.absolutePath
}
