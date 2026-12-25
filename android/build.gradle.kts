buildscript {
    repositories {
        google()
        mavenCentral()
    }
    dependencies {
        // Android's built-in Kotlin is older. Must match the Compose plugin above.
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.4.21")
    }
}

plugins {
    id("com.android.application") version "9.5.3" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.4.21" apply false
}
