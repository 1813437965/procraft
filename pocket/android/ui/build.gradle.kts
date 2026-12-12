import procraft.build.SharedSources

plugins {
    alias(libs.plugins.android.library)
    id("procraft.pocket.build")
    alias(libs.plugins.kotlin.compose)
}

// ProCraft Pocket's phone interface: its screens and their view models, on the core (../core).
// A library, so an app can host it (the app compiles its sources into both of its flavors):
// nothing here may belong to one app (no app ID, launcher, version or signing).
android {
    namespace = "io.github.artcraftandroid.procraftpocket"
    compileSdk = 37

    defaultConfig {
        minSdk = 26
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
    }
}

/**
 * The tablet app's helpers this module compiles too (under android/app/src/main/java), taken by
 * name: what a pointer is (pen, finger, palm) and how a pen leans, how a Reference window reads a
 * picture, the interface's own icons, hue, saturation and brightness, how a picture's colours go
 * to a palette, and how an animation becomes a video (its frames turned to the encoder's colours
 * and read back; its warnings go to Pocket's own AppLog). Compiled here, where the phone screens use them, as
 * some are internal to the module holding them.
 */
val sharedFromApp = listOf(
    "io/github/artcraftandroid/procraft/canvas/PenKeys.kt",
    "io/github/artcraftandroid/procraft/canvas/PenLean.kt",
    "io/github/artcraftandroid/procraft/canvas/ReferencePicture.kt",
    "io/github/artcraftandroid/procraft/canvas/VideoWriter.kt",
    "io/github/artcraftandroid/procraft/canvas/VideoFrames.kt",
    "io/github/artcraftandroid/procraft/canvas/Yuv.kt",
    "io/github/artcraftandroid/procraft/ui/Icons.kt",
    "io/github/artcraftandroid/procraft/ui/Hsv.kt",
    "io/github/artcraftandroid/procraft/canvas/KeptSecond.kt",
    "io/github/artcraftandroid/procraft/canvas/PendingBrushes.kt",
    "io/github/artcraftandroid/procraft/gallery/Palette.kt",
)

androidComponents {
    onVariants { variant ->
        val name = variant.name.replaceFirstChar { it.uppercase() }
        val shared = tasks.register<SharedSources>("sharedSources$name") {
            description = "Copies the tablet app's helpers the phone interface uses"
            from.set(rootProject.layout.projectDirectory.dir("app/src/main/java"))
            files.set(sharedFromApp)
        }
        variant.sources.java?.addGeneratedSourceDirectory(shared) { it.outputDir }
    }
}

dependencies {
    api(project(":pocket-core"))
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    // the app's coming to the front and going away, followed from the interface
    implementation("androidx.lifecycle:lifecycle-runtime-compose:${libs.versions.lifecycle.get()}")
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.material3)
    testImplementation(libs.junit)
}
