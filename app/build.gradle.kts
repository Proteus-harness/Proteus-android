plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val rust = rootProject.layout.projectDirectory.dir("native")
val androidTargets = rust.file("android-targets.tsv")
val androidAbis = providers.fileContents(androidTargets).asText.map { table ->
    table.lineSequence().filter(String::isNotEmpty).map { it.substringBefore('\t') }.toList()
}
// Only filter APK contents. Both libraries still come from the same locked
// Rust build; a regular build (including CI) stays universal.
val phoneAbi = providers.gradleProperty("phoneAbi").orNull?.also {
    require(it in androidAbis.get()) { "Unsupported phoneAbi: $it" }
}
val androidNdk = "23.2.8568313"
val ciRun = providers.gradleProperty("ciRunNumber").orNull?.toInt()

android {
    ndkVersion = androidNdk
    namespace = "dev.proteus.remote"
    compileSdk = 36

    defaultConfig {
        applicationId = "dev.proteus.remote"
        minSdk = 29
        targetSdk = 36
        versionCode = 11
        versionName = "0.2.5"
        ndk { abiFilters += phoneAbi?.let { listOf(it) } ?: androidAbis.get() }
    }
    buildTypes.getByName("release") {
        isMinifyEnabled = true
        isShrinkResources = true
        proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
    }
    // Direct downloads are not compressed by Play. Extract the selected ABI
    // on install instead of keeping both libraries uncompressed in the APK.
    packaging.jniLibs.useLegacyPackaging = true
    // Early phone installations were signed on the developer machine. Build an
    // update for those users only when explicitly requested on that machine.
    if (providers.gradleProperty("localPhoneUpdate").orNull == "true") {
        check(ciRun == null) { "CI must use the configured release signer" }
        buildTypes.getByName("release") { signingConfig = signingConfigs.getByName("debug") }
    }
    if (ciRun != null) {
        // The runner generates a new debug certificate for each build. Keep
        // previews separate from the installed app and its Desktop pairing.
        buildTypes.getByName("debug") {
            applicationIdSuffix = ".ci"
            versionNameSuffix = "-ci.$ciRun"
        }
        sourceSets.getByName("debug").res.directories.add("src/ci/res")
    }
    buildFeatures { compose = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.9.0")

    implementation(platform("androidx.compose:compose-bom:2025.10.01"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-core")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.4")
    implementation("androidx.lifecycle:lifecycle-viewmodel-ktx:2.9.4")

    implementation("androidx.camera:camera-camera2:1.5.1")
    implementation("androidx.camera:camera-lifecycle:1.5.1")
    implementation("androidx.camera:camera-view:1.5.1")
    implementation("com.google.zxing:core:3.5.4")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.10.2")
}

// Gradle tracks sources, not the contents of Cargo's potentially large target directory.
val rustInputs = rust.asFileTree.matching {
    include("src/**/*.rs", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "build.sh")
}

abstract class BuildIroh : DefaultTask() {
    @get:Inject abstract val runner: ExecOperations
    @get:Internal abstract val source: DirectoryProperty
    @get:Internal abstract val ndk: DirectoryProperty
    @get:OutputDirectory abstract val libraries: DirectoryProperty

    @TaskAction
    fun build() {
        runner.exec {
            workingDir(source)
            commandLine("bash", "build.sh", "android", ndk.get().asFile, libraries.get().asFile)
        }
    }
}

// Use Desktop's actual pixel art and palette source. Neither the launcher nor
// Compose maintains a second copy of the brand.
abstract class DesktopResources : DefaultTask() {
    @get:InputFile abstract val icon: RegularFileProperty
    @get:InputFile abstract val palette: RegularFileProperty
    @get:OutputDirectory abstract val resources: DirectoryProperty

    @TaskAction
    fun copyResources() {
        val out = resources.get()
        icon.get().asFile.copyTo(out.file("drawable-nodpi/ic_proteus.png").asFile, overwrite = true)
        palette.get().asFile.copyTo(out.file("raw/proteus_themes.json").asFile, overwrite = true)
    }
}

androidComponents.onVariants { variant ->
    val target = variant.name.replaceFirstChar { it.uppercase() }
    val desktop = rootProject.layout.projectDirectory.dir("branding")
    val artwork = tasks.register<DesktopResources>("copy${target}DesktopResources") {
        icon.set(desktop.file("icon.png"))
        palette.set(desktop.file("proteus.json"))
    }
    variant.sources.res?.addGeneratedSourceDirectory(artwork, DesktopResources::resources)
    val task = tasks.register<BuildIroh>("build${target}Iroh") {
        inputs.files(rustInputs)
        inputs.file(androidTargets)
        inputs.property("ndkVersion", androidNdk)
        source.set(rust)
        ndk.set(androidComponents.sdkComponents.ndkDirectory)
    }
    variant.sources.jniLibs?.addGeneratedSourceDirectory(task, BuildIroh::libraries)
}

val jvmDir = rust.dir("target/release")
val jvmLib = jvmDir.file(System.mapLibraryName("proteus_phone"))
val buildJvmIroh = tasks.register<Exec>("buildJvmIroh") {
    inputs.files(rustInputs)
    outputs.file(jvmLib)
    workingDir(rust)
    commandLine("bash", "build.sh", "jvm")
}

tasks.withType<Test>().configureEach {
    dependsOn(buildJvmIroh)
    inputs.file(jvmLib)
    jvmArgs("--enable-native-access=ALL-UNNAMED", "-Djava.library.path=${jvmDir.asFile}")
    // Never start the external Rust fixture test during a regular build.
    if (providers.environmentVariable("PROTEUS_TEST_PAIRING_FILE").orNull.isNullOrEmpty()) {
        exclude("**/DesktopInteropTest*")
    } else {
        outputs.upToDateWhen { false }
    }
}
