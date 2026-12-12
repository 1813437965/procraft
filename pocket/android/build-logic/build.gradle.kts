// What Pocket's modules (../core, ../ui) share in their builds: the Rust core's tasks and the
// version code. Plain Java against the Gradle API, so building it needs nothing downloaded but JUnit
// for its tests. The plugin `procraft.pocket.build` puts these classes on a build script's classpath.
plugins {
    `java-gradle-plugin`
}

repositories {
    mavenCentral()
}

dependencies {
    testImplementation("junit:junit:4.13.2")
}

tasks.withType<JavaCompile>().configureEach {
    options.release.set(17)
}

gradlePlugin {
    plugins {
        create("pocketBuild") {
            id = "procraft.pocket.build"
            implementationClass = "procraft.build.PocketBuildPlugin"
        }
    }
}
