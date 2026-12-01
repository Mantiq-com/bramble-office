// The note the app was left at (session.dart): written down, and opened again at the next start.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:notes/model.dart';
import 'package:notes/session.dart';

void main() {
  final lib = Library({
    'accounts': [
      {'id': 'LocalAccount', 'name': 'On My Phone', 'kind': 3},
    ],
    'folders': [
      {'id': 'n1', 'account': 'LocalAccount', 'name': 'Notes', 'default': true},
      {'id': 'w1', 'account': 'LocalAccount', 'name': 'Work'},
    ],
    'notes': [
      {'id': 'a', 'folder': 'w1', 'title': 'Plan'},
      {'id': 'gone', 'folder': 'n1', 'title': 'Old', 'deleted': true},
    ],
  });

  test('the session is read back as it was written', () {
    final dir = Directory.systemTemp.createTempSync('notes-session');
    final f = File('${dir.path}/session.json');
    expect(readSession(f), (note: null, folder: null));
    writeSession(f, (note: 'a', folder: 'w1'));
    expect(readSession(f), (note: 'a', folder: 'w1'));
    // back at the list when the app was left: no note to open
    writeSession(f, (note: null, folder: 'w1'));
    expect(readSession(f).note, isNull);
    // a file cut short reads as none
    f.writeAsStringSync('{"note": "a');
    expect(readSession(f), (note: null, folder: null));
    dir.deleteSync(recursive: true);
  });

  test('the app starts back on the note, over its folder\'s list', () {
    expect(resumable(lib, (note: 'a', folder: 'w1')), (note: 'a', place: const InFolder('w1')));
    // its list wasn't a folder's, or that folder is gone: All Notes
    expect(resumable(lib, (note: 'a', folder: null)), (note: 'a', place: const AllNotes()));
    expect(resumable(lib, (note: 'a', folder: 'nowhere')), (note: 'a', place: const AllNotes()));
  });

  test('a note deleted or gone since isn\'t opened', () {
    expect(resumable(lib, (note: 'gone', folder: 'n1')), isNull);
    expect(resumable(lib, (note: 'never', folder: 'n1')), isNull);
    expect(resumable(lib, (note: null, folder: 'n1')), isNull);
  });
}
