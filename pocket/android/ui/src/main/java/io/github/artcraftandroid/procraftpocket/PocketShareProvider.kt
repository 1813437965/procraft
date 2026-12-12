package io.github.artcraftandroid.procraftpocket

import androidx.core.content.FileProvider

/**
 * Hands the files Pocket shares (palettes, layers, artworks) to other apps, from the cache's share
 * folder only. A class of its own, so an app that has a file provider of its own can hold this one too
 * (two providers of one class can't both be in an app).
 */
class PocketShareProvider : FileProvider()
