package io.github.l41n_pr0t0.klink

import android.content.Context

/** What each failure code of the core (desktop/klink/src/failure.rs) says on screen. */
val FAILURES = mapOf(
    "clocks-differ" to R.string.failure_clocks_differ,
    "timed-out" to R.string.failure_timed_out,
    "canceled-by-peer" to R.string.failure_canceled_by_peer,
    "canceled" to R.string.failure_canceled,
    "not-reachable" to R.string.failure_not_reachable,
    "connection-lost" to R.string.failure_connection_lost,
    "unreadable" to R.string.failure_unreadable,
    "incomplete" to R.string.failure_incomplete,
    "no-space" to R.string.failure_no_space,
    "cannot-save" to R.string.failure_cannot_save,
)

fun failureText(context: Context, code: String): String = context.getString(FAILURES[code] ?: R.string.failure_unknown)
