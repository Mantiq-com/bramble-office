// Settings > Sync's pieces that need no engine (sync.dart): the last sync's age as the desktop
// says it, and the app's folder as File > Open… lists it.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:values/sync.dart';

void main() {
  test('the last sync reads as on the desktop', () {
    final now = DateTime.utc(2026, 11, 17, 12);
    double at(Duration d) => now.subtract(d).millisecondsSinceEpoch / 1000;
    expect(ago(at(const Duration(seconds: 20)), now: now), 'Just now');
    expect(ago(at(const Duration(minutes: 1)), now: now), '1 minute ago');
    expect(ago(at(const Duration(minutes: 5)), now: now), '5 minutes ago');
    expect(ago(at(const Duration(hours: 3)), now: now), '3 hours ago');
    expect(ago(at(const Duration(days: 2)), now: now), '2026-11-15');
  });

  test('the folder lists its documents, newest first, packages as one', () {
    final dir = Directory.systemTemp.createTempSync('sync-list');
    void file(String rel, DateTime t) {
      final f = File('${dir.path}/$rel')..createSync(recursive: true);
      f.setLastModifiedSync(t);
    }

    file('Old.xlsx', DateTime(2026, 1, 1));
    file('Work/New Budget.xlsx', DateTime(2026, 11, 1));
    file('.hidden.xlsx', DateTime(2026, 11, 2));
    file('notes.bin', DateTime(2026, 11, 3));
    file('Deck.numbers/Index.zip', DateTime(2026, 6, 1));
    final names = [for (final d in documentsIn(dir.path)) d.$2];
    // (a package's time is its folder's: made just now)
    expect(names, ['Deck.numbers', 'Work/New Budget.xlsx', 'Old.xlsx']);
    expect(documentsIn('${dir.path}/missing'), isEmpty);
    dir.deleteSync(recursive: true);
  });
}
