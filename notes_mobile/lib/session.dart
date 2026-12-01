// The note that was on screen when the app left it (session.json in the app's folder), so a
// start after Android closed the app comes back to that note instead of the folders. (What's
// typed is saved by the editor itself, a second after the last change and when the app leaves
// the screen: editor.dart.)
import 'dart:convert';
import 'dart:io';

import 'package:flutter/widgets.dart';

import 'model.dart';
import 'state.dart';

/// What the session's file holds: the note on screen (null: none was) and the folder its list
/// showed (null: not a folder's).
typedef NoteSession = ({String? note, String? folder});

NoteSession readSession(File file) {
  try {
    final j = jsonDecode(file.readAsStringSync()) as Map<String, dynamic>;
    return (note: j['note'] as String?, folder: j['folder'] as String?);
  } catch (_) {
    return (note: null, folder: null);
  }
}

void writeSession(File file, NoteSession s) {
  try {
    file.writeAsStringSync(jsonEncode({'note': s.note, 'folder': s.folder}));
  } catch (_) {}
}

/// Where the session's note opens: null when it isn't there any more (deleted since, by a sync
/// say); else the note and the list under it (its folder's, or All Notes).
({String note, Place place})? resumable(Library lib, NoteSession last) {
  final n = last.note == null ? null : lib.note(last.note!);
  if (n == null || n.deleted) return null;
  return (note: n.id, place: last.folder != null && lib.folder(last.folder!) != null ? InFolder(last.folder!) : const AllNotes());
}

/// Back on the session's note when it's still there. Whether there was one.
bool resumeSession(AppState s, NoteSession last) {
  final r = resumable(s.lib, last);
  if (r == null) return false;
  s.place = r.place;
  s.noteId = r.note;
  s.resume = true;
  return true;
}

/// Writes the session whenever the app leaves the screen.
class SessionKeeper with WidgetsBindingObserver {
  SessionKeeper(this.app, this.file);
  final AppState app;
  final File file;

  void start() => WidgetsBinding.instance.addObserver(this);

  /// The note on screen now: the open one while its editor shows (a phone back at the list
  /// still has it as its last, but isn't on it).
  NoteSession get now {
    final p = app.place;
    return (note: app.beforeSync != null ? app.noteId : null, folder: p is InFolder ? p.id : null);
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state != AppLifecycleState.resumed) writeSession(file, now);
  }
}
