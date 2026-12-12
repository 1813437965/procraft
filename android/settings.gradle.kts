pluginManagement {
    // ProCraft Pocket's build logic (the plugin procraft.pocket.build), with Pocket's modules below
    if (providers.gradleProperty("procraft.pocket").orNull == "true") {
        includeBuild("../pocket/android/build-logic")
    }
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        mavenCentral()
        gradlePluginPortal()
    }
}

@Suppress("UnstableApiUsage")
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "ProCraft"
include(":app")
// ProCraft Pocket's phone interface, in ../pocket, as a library with the core as one under it, for
// its own tests (the app compiles the interface's sources itself, and its pocket flavor is the
// ProCraft Pocket download). Built only with -Pprocraft.pocket=true, so the app's builds stay as
// they were.
if (providers.gradleProperty("procraft.pocket").orNull == "true") {
    for ((name, dir) in listOf("pocket-core" to "core", "pocket-ui" to "ui")) {
        include(":$name")
        project(":$name").projectDir = file("../pocket/android/$dir")
    }
}
