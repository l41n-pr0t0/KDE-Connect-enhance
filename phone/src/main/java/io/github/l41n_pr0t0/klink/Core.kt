package io.github.l41n_pr0t0.klink

/** The Rust core (phone/core, the same core as the desktop's). */
object Core {
    init { System.loadLibrary("klinkcore") }

    /** Starts the core once per process; it listens for commands on [control]. */
    external fun start(config: String, control: String, downloads: String)

    /** Why the core stopped, or "" while it runs. */
    external fun lastError(): String
}
