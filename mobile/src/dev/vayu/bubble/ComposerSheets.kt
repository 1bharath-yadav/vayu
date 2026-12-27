package dev.vayu.bubble

import android.Manifest
import android.app.AlertDialog
import android.app.Dialog
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.text.Editable
import android.text.TextUtils
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.PopupWindow
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.io.File

/**
 * Android composer `+` popup menu (Camera, Photos, Files, Project, Live, Skills),
 * searchable Skills bottom sheet, and rich document/image attachment cards.
 */
internal fun MainActivity.showComposerAddMenu(anchor: View) {
    val ctx = this
    val panel = LinearLayout(ctx).apply {
        orientation = LinearLayout.VERTICAL
        background = roundedBg(UiPalette.surface, dp(20).toFloat(), UiPalette.border, dp(1))
        setPadding(dp(8), dp(8), dp(8), dp(8))
        elevation = dp(10).toFloat()
    }
    var popup: PopupWindow? = null

    fun addRow(iconKind: String, label: String, accentDot: Boolean = false, onClick: () -> Unit) {
        val r = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = roundedBg(Color.TRANSPARENT, dp(12).toFloat())
            setPadding(dp(14), dp(12), dp(16), dp(12))
            isClickable = true
            isFocusable = true
            addView(
                NavIconView(ctx, iconKind, sizeDp = 20, color = if (accentDot) UiPalette.accent else UiPalette.text),
                LinearLayout.LayoutParams(dp(20), dp(20)).apply { marginEnd = dp(14) },
            )
            addView(
                TextView(ctx).apply {
                    text = label
                    textSize = 15.5f
                    setTextColor(UiPalette.text)
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            if (accentDot) {
                addView(
                    View(ctx).apply { background = roundedBg(UiPalette.accent, dp(999).toFloat()) },
                    LinearLayout.LayoutParams(dp(8), dp(8)),
                )
            }
            setOnClickListener {
                popup?.dismiss()
                onClick()
            }
        }
        panel.addView(r, LinearLayout.LayoutParams(dp(224), ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    addRow("camera", "Camera") { launchCameraCapture() }
    addRow("photos", "Photos") { pickPhotoToAttach() }
    addRow("file_plus", "Files") { pickFileToAttach() }
    addRow("projects", "Project") { showProjectPickerSheet() }
    panel.addView(
        View(ctx).apply { setBackgroundColor(UiPalette.border) },
        LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1)).apply {
            setMargins(dp(10), dp(6), dp(10), dp(6))
        },
    )
    addRow("live", if (liveRunning) "Stop Live" else "Live voice", accentDot = liveRunning) {
        if (liveRunning) stopLiveFromUi() else startLiveFromUi()
    }
    addRow("plugins", "Connectors") { selectTab("plugins") }
    addRow("skills", "Skills") { showSkillsSheet() }

    popup = PopupWindow(panel, ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, true).apply {
        isOutsideTouchable = true
        setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
        elevation = dp(12).toFloat()
    }
    panel.measure(
        View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED),
        View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED),
    )
    val loc = IntArray(2)
    anchor.getLocationInWindow(loc)
    val yOff = loc[1] - panel.measuredHeight - dp(12)
    popup.showAtLocation(anchor, Gravity.NO_GRAVITY, loc[0], yOff.coerceAtLeast(dp(24)))
}

internal fun MainActivity.launchCameraCapture() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M &&
        checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED
    ) {
        requestPermissions(arrayOf(Manifest.permission.CAMERA), MainActivity.REQ_CAMERA_PERM)
        return
    }
    val fileName = "vayu_${System.currentTimeMillis()}.jpg"
    val outUri: Uri? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        runCatching {
            val values = ContentValues().apply {
                put(MediaStore.Images.Media.DISPLAY_NAME, fileName)
                put(MediaStore.Images.Media.MIME_TYPE, "image/jpeg")
                put(MediaStore.Images.Media.RELATIVE_PATH, "${Environment.DIRECTORY_PICTURES}/Vayu")
            }
            contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)
        }.getOrNull()
    } else {
        null
    }
    val intent = Intent(MediaStore.ACTION_IMAGE_CAPTURE).apply {
        if (outUri != null) {
            putExtra(MediaStore.EXTRA_OUTPUT, outUri)
            addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
    }
    pendingCameraUri = outUri
    runCatching {
        @Suppress("DEPRECATION")
        startActivityForResult(intent, MainActivity.REQ_CAMERA_CAPTURE)
    }.onFailure {
        pendingCameraUri?.let { runCatching { contentResolver.delete(it, null, null) } }
        pendingCameraUri = null
        Toast.makeText(this, "No camera app available", Toast.LENGTH_SHORT).show()
    }
}

internal fun MainActivity.pickPhotoToAttach() {
    val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
        addCategory(Intent.CATEGORY_OPENABLE)
        type = "image/*"
    }
    runCatching {
        @Suppress("DEPRECATION")
        startActivityForResult(intent, MainActivity.REQ_PICK_PHOTO)
    }.onFailure {
        Toast.makeText(this, "No photo picker available", Toast.LENGTH_SHORT).show()
    }
}

internal fun MainActivity.showProjectPickerSheet() {
    val names = (listOf("No project") + projects.map { it.name }).toTypedArray()
    AlertDialog.Builder(this)
        .setTitle("Project")
        .setItems(names) { _, idx ->
            if (idx == 0) {
                activeProjectId = ""
                activeProjectName = ""
            } else {
                val p = projects[idx - 1]
                activeProjectId = p.id
                activeProjectName = p.name
            }
            prefs().edit().putString(MainActivity.KEY_ACTIVE_PROJECT, activeProjectId).apply()
            updateHeaderTitle()
            renderRefresh()
        }
        .show()
}

internal fun MainActivity.showSkillsSheet() {
    val ctx = this
    val dialog = Dialog(ctx)
    dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
    dialog.window?.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))

    val sheet = LinearLayout(ctx).apply {
        orientation = LinearLayout.VERTICAL
        background = roundedBg(UiPalette.surface, dp(24).toFloat(), UiPalette.border, dp(1))
        setPadding(dp(16), dp(10), dp(16), dp(16))
    }
    sheet.addView(
        View(ctx).apply { background = roundedBg(UiPalette.border, dp(999).toFloat()) },
        LinearLayout.LayoutParams(dp(42), dp(4)).apply { gravity = Gravity.CENTER_HORIZONTAL; bottomMargin = dp(10) },
    )
    val topBar = FrameLayout(ctx).apply {
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(38))
        addView(
            makeIconCircleBtn("close", 34, Color.TRANSPARENT, UiPalette.text) { dialog.dismiss() },
            FrameLayout.LayoutParams(dp(34), dp(34), Gravity.START or Gravity.CENTER_VERTICAL),
        )
        addView(
            TextView(ctx).apply {
                text = "Skills"
                textSize = 16.5f
                typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
                setTextColor(UiPalette.text)
            },
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER),
        )
    }
    sheet.addView(topBar)

    val searchWrap = LinearLayout(ctx).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        background = roundedBg(UiPalette.surfaceAlt, dp(999).toFloat(), UiPalette.border, dp(1))
        setPadding(dp(14), dp(2), dp(14), dp(2))
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(8)
            bottomMargin = dp(10)
        }
        addView(
            NavIconView(ctx, "search", sizeDp = 16, color = UiPalette.muted),
            LinearLayout.LayoutParams(dp(16), dp(16)).apply { marginEnd = dp(8) },
        )
    }
    val searchIn = EditText(ctx).apply {
        hint = "Search skills"
        setHintTextColor(UiPalette.muted)
        setTextColor(UiPalette.text)
        textSize = 14.5f
        background = null
        isSingleLine = true
        setPadding(0, dp(9), 0, dp(9))
    }
    searchWrap.addView(searchIn, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
    sheet.addView(searchWrap)

    val listBox = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
    val scroll = ScrollView(ctx).apply {
        addView(listBox)
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(360))
    }
    sheet.addView(scroll)

    val expandedIds = mutableSetOf<String>()
    fun rebuild(query: String) {
        listBox.removeAllViews()
        val q = query.trim().lowercase()
        val filtered = skillsList.filter {
            q.isEmpty() || it.id.lowercase().contains(q) || it.name.lowercase().contains(q) || it.description.lowercase().contains(q)
        }
        if (filtered.isEmpty()) {
            listBox.addView(makeLabel("No matching skills", 13f, UiPalette.muted).apply { setPadding(dp(8), dp(18), dp(8), dp(18)) })
            return
        }
        for (sk in filtered) {
            val isExp = sk.id in expandedIds
            val row = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(6), dp(12), dp(4), dp(12))
                isClickable = true
                setOnClickListener {
                    val cur = composerInput?.text?.toString().orEmpty()
                    val next = if (cur.isBlank()) "/${sk.id} " else "${cur.trimEnd()} /${sk.id} "
                    composerInput?.setText(next)
                    composerInput?.setSelection(next.length)
                    updateComposerActions()
                    dialog.dismiss()
                }
            }
            val textCol = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                addView(TextView(ctx).apply {
                    text = "/${sk.id}"
                    textSize = 15f
                    typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
                    setTextColor(UiPalette.text)
                })
                if (sk.description.isNotBlank()) {
                    val descTv = TextView(ctx).apply {
                        text = sk.description
                        textSize = 13f
                        setTextColor(UiPalette.muted)
                        maxLines = if (isExp) 10 else 2
                        ellipsize = TextUtils.TruncateAt.END
                    }
                    addView(descTv, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(2) })
                    if (sk.description.length > 72) {
                        val more = TextView(ctx).apply {
                            text = if (isExp) "Show less" else "See more"
                            textSize = 12f
                            setTextColor(UiPalette.text)
                            setPadding(0, dp(3), 0, 0)
                            setOnClickListener {
                                if (isExp) expandedIds.remove(sk.id) else expandedIds.add(sk.id)
                                rebuild(searchIn.text?.toString().orEmpty())
                            }
                        }
                        addView(more)
                    }
                }
            }
            row.addView(textCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
            row.addView(
                makeIconCircleBtn("info", 32, Color.TRANSPARENT, UiPalette.muted) {
                    AlertDialog.Builder(ctx).setTitle("/${sk.id}").setMessage(sk.description.ifBlank { sk.name }).setPositiveButton("OK", null).show()
                },
            )
            listBox.addView(row)
            listBox.addView(
                View(ctx).apply { setBackgroundColor(UiPalette.border) },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1)),
            )
        }
    }

    searchIn.addTextChangedListener(object : TextWatcher {
        override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
        override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) { rebuild(s?.toString().orEmpty()) }
        override fun afterTextChanged(s: Editable?) {}
    })
    rebuild("")

    dialog.setContentView(sheet)
    dialog.window?.apply {
        setGravity(Gravity.BOTTOM)
        setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
    }
    dialog.show()
}

internal fun MainActivity.buildAttachmentCard(
    att: AttachedFile,
    onRemove: (() -> Unit)? = null,
): View {
    val ext = att.name.substringAfterLast('.', "").uppercase().take(4).ifBlank { "FILE" }
    val wrap = FrameLayout(this).apply {
        layoutParams = LinearLayout.LayoutParams(dp(if (onRemove != null) 196 else 188), dp(64)).apply {
            marginEnd = dp(8)
        }
    }
    val card = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        background = roundedBg(UiPalette.surfaceAlt, dp(12).toFloat(), UiPalette.border, dp(1))
        setPadding(dp(9), dp(8), dp(10), dp(8))
    }
    val badge = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER_HORIZONTAL or Gravity.BOTTOM
        background = roundedBg(UiPalette.surface, dp(7).toFloat(), UiPalette.border, dp(1))
        setPadding(dp(4), dp(6), dp(4), dp(4))
        addView(View(this@buildAttachmentCard).apply { setBackgroundColor(UiPalette.border) }, LinearLayout.LayoutParams(dp(20), dp(2)).apply { bottomMargin = dp(3) })
        addView(View(this@buildAttachmentCard).apply { setBackgroundColor(UiPalette.border) }, LinearLayout.LayoutParams(dp(16), dp(2)).apply { bottomMargin = dp(3) })
        addView(TextView(this@buildAttachmentCard).apply {
            text = ext
            textSize = 8f
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            setTextColor(UiPalette.muted)
        })
    }
    card.addView(badge, LinearLayout.LayoutParams(dp(34), dp(40)).apply { marginEnd = dp(9) })

    val metaCol = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        addView(TextView(this@buildAttachmentCard).apply {
            text = att.name
            textSize = 12f
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            setTextColor(UiPalette.text)
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.MIDDLE
        })
        val subRow = LinearLayout(this@buildAttachmentCard).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        if (att.uploading) {
            subRow.addView(ProgressBar(this@buildAttachmentCard).apply {
                isIndeterminate = true
            }, LinearLayout.LayoutParams(dp(12), dp(12)).apply { marginEnd = dp(5) })
            subRow.addView(makeLabel("Uploading…", 10.5f, UiPalette.muted))
        } else {
            val sub = if (att.lines > 0) "${att.lines} lines" else "${(att.sizeBytes / 1024L).coerceAtLeast(1L)} KB"
            subRow.addView(makeLabel(sub, 10.5f, UiPalette.muted))
        }
        addView(subRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(2) })
    }
    card.addView(metaCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
    wrap.addView(card, FrameLayout.LayoutParams(dp(188), dp(56), Gravity.BOTTOM or Gravity.START))

    if (onRemove != null) {
        wrap.addView(
            makeCircleBtn("✕", 20, UiPalette.surface, UiPalette.muted) { onRemove() }.apply {
                background = roundedBg(UiPalette.surface, dp(999).toFloat(), UiPalette.border, dp(1))
            },
            FrameLayout.LayoutParams(dp(22), dp(22), Gravity.TOP or Gravity.END),
        )
    }
    return wrap
}

internal fun MainActivity.stageComposerUri(uri: Uri) {
    val placeholder = AttachedFile(name = "Attaching…", content = "", sizeBytes = 0L, truncated = false, uploading = true)
    attachedFiles.add(placeholder)
    renderAttachChip()
    io.execute {
        var name = uri.lastPathSegment?.substringAfterLast('/') ?: "file"
        var size = 0L
        runCatching {
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
                if (c.moveToFirst()) {
                    c.getString(0)?.takeIf { it.isNotBlank() }?.let { name = it }
                    if (!c.isNull(1)) size = c.getLong(1)
                }
            }
        }
        val mime = contentResolver.getType(uri).orEmpty()
        val stagedPath = SharedFiles.stageUriToShared(this, uri, attachedFiles.size)
        var content = ""
        var truncated = false
        var lines = 0
        if (isReadableTextFile(name, mime)) {
            runCatching {
                contentResolver.openInputStream(uri)?.use { stream ->
                    val buf = ByteArray(MainActivity.MAX_ATTACH_BYTES + 1)
                    var total = 0
                    while (total < buf.size) {
                        val n = stream.read(buf, total, buf.size - total)
                        if (n <= 0) break
                        total += n
                    }
                    truncated = total > MainActivity.MAX_ATTACH_BYTES
                    val bytes = buf.copyOf(total.coerceAtMost(MainActivity.MAX_ATTACH_BYTES))
                    content = String(bytes, Charsets.UTF_8)
                    lines = content.lines().size.coerceAtLeast(1)
                    if (size <= 0L) size = bytes.size.toLong()
                }
            }
        }
        val ready = AttachedFile(name = name, content = content, sizeBytes = size, truncated = truncated, sharedPath = stagedPath, mime = mime, lines = lines, uploading = false)
        runOnUiThread {
            val idx = attachedFiles.indexOf(placeholder)
            if (idx >= 0) attachedFiles[idx] = ready else attachedFiles.add(ready)
            renderAttachChip()
        }
    }
}
