import java.io.ByteArrayOutputStream
import java.util.Properties
import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// The Rust half of the app: the `procraft-core` crate (crates/core) in the ProCraft cargo
// workspace, one folder up.
val cargoWorkspaceDir: File = rootDir.parentFile
val rustAbis: List<String> =
    providers.gradleProperty("procraft.abis").getOrElse("arm64-v8a,x86_64").split(',').map { it.trim() }.filter { it.isNotEmpty() }
val minApi = 26

// The app's version: gradle.properties' procraft.version, or the version tag's when the release
// workflow builds a release or a nightly. The version code follows from it (0.0.1-beta → 101,
// 0.0.1-beta.2 → 102, 0.0.1 → 199, 0.1.0-beta → 10001), so a pre-release comes before its release
// and every release before the next version's pre-releases; times ten plus the ABI of a one-ABI
// build (armeabi-v7a 1, arm64-v8a 2, x86_64 3; 0 for several), so each APK of a release has its
// own code. A nightly (<version>-nightly.<YYYYMMDD>.<n>) is named in full, so About and the log say
// which build runs, but keeps its version's code: Android installs an APK over one with the same
// code, so a nightly goes over the release it was built from (and that release back over it), and
// the next release's higher code over it. The core's library is built with the same name
// (PROCRAFT_APP_VERSION).
val appVersion: String = providers.gradleProperty("procraft.version").get()
val appVersionCode: Int = versionCodeOf(appVersion, "procraft.version", "procraft.versionCode")

// ProCraft Pocket, the same app under its own app ID, starting on the phone interface: its version
// and code are numbered the same way, from ../pocket/android/version.properties or -Ppocket.version
val pocketVersions = Properties().apply { file("../../pocket/android/version.properties").reader().use { load(it) } }
fun pocketProperty(name: String): String? = providers.gradleProperty(name).orNull ?: pocketVersions.getProperty(name)
val pocketVersion: String = requireNotNull(pocketProperty("pocket.version"))
val pocketVersionCode: Int = versionCodeOf(pocketVersion, "pocket.version", "pocket.versionCode", pocketProperty("pocket.versionCode"))

fun versionCodeOf(
    appVersion: String,
    versionName: String,
    codeName: String,
    listedCode: String? = providers.gradleProperty(codeName).orNull,
): Int = run {
    val released = appVersion.replace(Regex("""-nightly\.\d{8}\.[1-9]\d*$"""), "")
    val m = requireNotNull(Regex("""(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z-]+?(\.(\d+))?)?""").matchEntire(released)) {
        "$versionName $appVersion is not a version like 1.2.3, 1.2.3-beta or 1.2.3-beta.4"
    }
    val (major, minor, patch) = m.groupValues.subList(1, 4).map { it.toInt() }
    val pre = if (m.groupValues[4].isEmpty()) null else m.groupValues[6].toIntOrNull() ?: 1
    require(minor < 100 && patch < 100 && (pre ?: 1) in 1..98) {
        "$versionName $appVersion: minor and patch must be under 100, and a pre-release's number 1 to 98"
    }
    val base = ((major * 100 + minor) * 100 + patch) * 100 + (pre ?: 99)
    listedCode?.let { listed ->
        require(listed.trim().toIntOrNull() == base) {
            "$codeName=$listed, but version $appVersion's is $base (set both before tagging)"
        }
    }
    val abi = when (rustAbis.singleOrNull()) {
        "armeabi-v7a" -> 1
        "arm64-v8a" -> 2
        "x86_64" -> 3
        else -> 0
    }
    base * 10 + abi
}

// The release key, when the build is given one (the release workflow passes it from the
// repository's secrets). Without one a release build is signed with the debug key: it installs,
// but it can't update a published release; or, with -Pprocraft.unsigned=true, not signed at all.
val releaseKeystore: String? = providers.environmentVariable("PROCRAFT_KEYSTORE").orNull
val unsignedRelease: Boolean = providers.gradleProperty("procraft.unsigned").orNull == "true"

/** rustup's `cargo` (Android Studio may not see rustup's PATH), else `cargo` from PATH; `CARGO` overrides. */
val cargoExecutable: String = run {
    val exe = if (System.getProperty("os.name").lowercase().startsWith("windows")) "cargo.exe" else "cargo"
    val rustup = File(System.getProperty("user.home"), ".cargo/bin/$exe")
    providers.environmentVariable("CARGO").orNull ?: if (rustup.isFile) rustup.absolutePath else exe
}

/** Builds `libprocraft_core.so` (release profile) for each ABI with cargo-ndk. */
abstract class CargoNdkBuild : DefaultTask() {
    @get:Inject abstract val execOperations: ExecOperations
    @get:Input abstract val cargo: Property<String>
    @get:Input abstract val workspaceDir: Property<String>
    @get:Input abstract val ndkDir: Property<String>
    @get:Input abstract val abis: ListProperty<String>
    @get:Input abstract val apiLevel: Property<Int>
    @get:Input abstract val appVersion: Property<String>
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun build() {
        val targets = abis.get().flatMap { listOf("-t", it) }
        val out = outputDir.get().asFile.absolutePath
        // the library mustn't hold the paths it was built in (panic locations name source files);
        // the standard library's source goes under the name rustc gives it without the rust-src
        // component (/rustc/<commit>/), as with it installed rustc names the local copy instead
        val cargoHome = System.getenv("CARGO_HOME")?.takeIf { it.isNotBlank() } ?: File(System.getProperty("user.home"), ".cargo").absolutePath
        val commit = rustc("-vV").lineSequence().first { it.startsWith("commit-hash:") }.substringAfter(':').trim()
        val stdSource = File(rustc("--print", "sysroot"), "lib/rustlib/src/rust").absolutePath
        val remap = listOf(
            "--remap-path-prefix=${File(workspaceDir.get()).absolutePath}=/procraft",
            "--remap-path-prefix=$cargoHome=/cargo",
            "--remap-path-prefix=$stdSource=/rustc/$commit/",
        )
        execOperations.exec {
            workingDir(workspaceDir.get())
            environment("ANDROID_NDK_HOME", ndkDir.get())
            environment("PROCRAFT_APP_VERSION", appVersion.get())
            environment("CARGO_ENCODED_RUSTFLAGS", remap.joinToString("\u001f"))
            // never incremental: it splits the code differently, and the library would differ from a release's
            environment("CARGO_INCREMENTAL", "0")
            // from Cargo.lock as it is: a build of the same commit elsewhere (F-Droid's) comes out the same
            commandLine(
                listOf(cargo.get(), "ndk") + targets +
                    listOf("--platform", apiLevel.get().toString(), "-o", out, "build", "--release", "--locked", "-p", "procraft-core", "--lib"),
            )
        }
        // only the app's library ships (cargo-ndk copies any other shared library cargo left)
        File(out).walk().filter { it.isFile && it.name != "libprocraft_core.so" }.forEach { it.delete() }
    }

    /** What `rustc` prints for `args`, run where cargo runs it (the same toolchain). */
    private fun rustc(vararg args: String): String {
        val cargoFile = File(cargo.get())
        val rustc = if (cargoFile.isAbsolute) cargoFile.resolveSibling(cargoFile.name.replace("cargo", "rustc")).path else "rustc"
        val printed = ByteArrayOutputStream()
        execOperations.exec {
            workingDir(workspaceDir.get())
            commandLine(listOf(rustc) + args)
            standardOutput = printed
        }
        return printed.toString().trim()
    }
}

/** Copies the phone interface's own package (not the stand-ins it keeps for the app's classes) for the app to compile. */
abstract class PocketSources : DefaultTask() {
    @get:Inject abstract val files: FileSystemOperations
    @get:InputDirectory @get:PathSensitive(PathSensitivity.RELATIVE) abstract val from: DirectoryProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun copy() {
        files.sync {
            from(this@PocketSources.from) { include("io/github/artcraftandroid/procraftpocket/**") }
            into(outputDir)
        }
    }
}

/** Generates the Kotlin bindings from the library cargo built (UniFFI library mode). */
abstract class UniffiBindgen : DefaultTask() {
    @get:Inject abstract val execOperations: ExecOperations
    @get:Input abstract val cargo: Property<String>
    @get:Input abstract val workspaceDir: Property<String>
    @get:InputFile @get:PathSensitive(PathSensitivity.NONE) abstract val library: RegularFileProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun generate() {
        val out = outputDir.get().asFile
        out.deleteRecursively()
        out.mkdirs()
        execOperations.exec {
            workingDir(workspaceDir.get())
            commandLine(
                cargo.get(), "run", "--quiet", "--locked", "-p", "procraft-bindgen", "--",
                "generate", library.get().asFile.absolutePath, "--language", "kotlin", "--out-dir", out.absolutePath, "--no-format",
            )
        }
    }
}

android {
    namespace = "io.github.artcraftandroid.procraft"
    compileSdk = 37
    ndkVersion = "29.0.14206865"

    defaultConfig {
        applicationId = "io.github.artcraftandroid.procraft"
        minSdk = minApi
        targetSdk = 36
        versionCode = appVersionCode
        versionName = appVersion
        ndk { abiFilters.addAll(rustAbis) }
    }

    // Both downloads carry both interfaces (the full one and the phone's, Pocket), from one source:
    // they differ in app ID, name, icon, version and the interface a first start shows
    // (bool/phone_interface_first, src/pocket/res)
    flavorDimensions += "edition"
    productFlavors {
        create("full") {
            dimension = "edition"
            isDefault = true
        }
        create("pocket") {
            dimension = "edition"
            applicationId = "io.github.artcraftandroid.procraftpocket"
            versionCode = pocketVersionCode
            versionName = pocketVersion
        }
    }
    // the phone interface's screens (../pocket/android/ui), compiled here with the app rather than
    // as their module: that module compiles its own copies of the app's helpers and the core's
    // bindings, which would be in the app twice. Its code comes in by its package (pocketSources
    // below: not its stand-ins for the app's own classes), its resources as they are.
    sourceSets.getByName("main") {
        res.srcDir("../../pocket/android/ui/src/main/res")
    }

    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = providers.environmentVariable("PROCRAFT_KEYSTORE_PASSWORD").orNull
                keyAlias = providers.environmentVariable("PROCRAFT_KEY_ALIAS").orNull
                keyPassword = providers.environmentVariable("PROCRAFT_KEY_PASSWORD").orNull
            }
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = if (unsignedRelease) null else signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
            vcsInfo { include = false }
        }
    }
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
    }
    // Robolectric's Android for the Compose touch tests
    testOptions {
        unitTests.isIncludeAndroidResources = true
    }
}

androidComponents {
    onVariants { variant ->
        val name = variant.name.replaceFirstChar { it.uppercase() }
        // the task's own appVersion hides the script's inside the block
        val appVersionName = if (variant.flavorName == "pocket") pocketVersion else appVersion
        val cargoBuild = tasks.register<CargoNdkBuild>("cargoBuild$name") {
            group = "rust"
            description = "Builds libprocraft_core.so for $rustAbis"
            cargo.set(cargoExecutable)
            workspaceDir.set(cargoWorkspaceDir.absolutePath)
            ndkDir.set(androidComponents.sdkComponents.ndkDirectory.map { it.asFile.absolutePath })
            abis.set(rustAbis)
            apiLevel.set(minApi)
            appVersion.set(appVersionName)
            // cargo knows what changed
            outputs.upToDateWhen { false }
        }
        val bindgen = tasks.register<UniffiBindgen>("uniffiBindgen$name") {
            group = "rust"
            description = "Generates the Kotlin bindings of libprocraft_core.so"
            cargo.set(cargoExecutable)
            workspaceDir.set(cargoWorkspaceDir.absolutePath)
            library.set(cargoBuild.flatMap { it.outputDir.file("${rustAbis.first()}/libprocraft_core.so") })
        }
        val pocketSources = tasks.register<PocketSources>("pocketSources$name") {
            description = "Copies the phone interface's sources"
            from.set(rootProject.layout.projectDirectory.dir("../pocket/android/ui/src/main/java"))
        }
        variant.sources.java?.addGeneratedSourceDirectory(pocketSources, PocketSources::outputDir)
        variant.sources.jniLibs?.addGeneratedSourceDirectory(cargoBuild, CargoNdkBuild::outputDir)
        variant.sources.java?.addGeneratedSourceDirectory(bindgen, UniffiBindgen::outputDir)
    }
}

tasks.configureEach {
    if (name.contains("ArtProfile")) enabled = false
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    // the phone interface follows the app coming to the front and going away
    implementation("androidx.lifecycle:lifecycle-runtime-compose:${libs.versions.lifecycle.get()}")
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.input.motionprediction)
    implementation(libs.androidx.webkit)
    implementation(libs.jna) { artifact { type = "aar" } }
    testImplementation(libs.junit)
    testImplementation(platform(libs.androidx.compose.bom))
    testImplementation(libs.androidx.compose.ui.test.junit4)
    testImplementation(libs.robolectric)
}
