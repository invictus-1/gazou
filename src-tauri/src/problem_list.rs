//! What can go wrong in Gazou: a number that never changes, where it was, what happened, what to try.
//! These words are all the problem log ever says (see `problems.rs`).
//!
//! What someone looks at is their own business, also what kind of file it is. What only one kind can
//! cause (a codec that isn't there, a camera file without a preview) is noted as if it could have been
//! any picture: in the same words, from the same line, and without a number.

pub const APP: &str = "Gazou";

/// Gazou's own source files, the only names an entry may give as its place. A test compares them with
/// the folders in `SOURCES`. Some are named after a kind of picture: what runs there goes through
/// `trouble::inside`, so they never get into an entry.
pub const FILES: &[&str] = &[
    "defaults.rs", "dragout.rs", "folderhost.rs", "kept.rs", "language.rs", "lib.rs", "main.rs", "metadata.rs", "orient.rs", "pixels.rs", "problem_list.rs",
    "problem_share.rs", "problems.rs", "problems_test.rs", "ratings.rs", "rawpreview.rs", "shellorder.rs", "titlebar.rs", "trouble.rs",
    "update.rs", "wic.rs", "winstate.rs", "words.rs", "words_list.rs",
];
#[cfg(test)]
pub const SOURCES: &[&str] = &["src"];

crate::problems! {
    Crash = 1, "Inside Gazou", "Something failed that shouldn't have.", "If it keeps happening, copy the report below and send it to whoever helps you with Gazou.";
    ClosedUnexpectedly = 2, "The last time Gazou was open", "It ended without closing. It crashed, or it was ended from outside, in Task Manager for example.", "If it keeps happening, look for other entries around the same time.";
    OtherCrash = 3, "Inside another Gazou window", "Something failed that shouldn't have, then or some time before.", "If it keeps happening, copy the report below and send it to whoever helps you with Gazou.";
    Page = 4, "Gazou's window", "Part of the window stopped working.", "Close Gazou and open it again.";

    Show = 10, "Opening a picture", "It couldn't be shown.", "It may be damaged, gone, or of a kind Gazou can't show. Try it in another program.";
    Inside = 11, "Working with pictures", "Something in Gazou failed that shouldn't have. Gazou went on without it.", "If it keeps happening, copy the report below and send it to whoever helps you with Gazou.";
    Folder = 12, "Opening a folder", "Windows couldn't read it.", "Check that its drive is connected, and that you may open that folder.";
    Cache = 13, "Keeping small copies of pictures", "They couldn't be saved, so pictures may open more slowly or not at all.", "Check that the disk isn't full.";

    Save = 20, "Saving a picture", "Windows couldn't write the file. If there was one, it's as it was.", "Check that the disk isn't full, that the file isn't read-only, and that no other program has it open.";
    Change = 21, "Changing, copying or using a picture", "It couldn't be read or made. The file is as it was.", "Try it once more. The picture may be damaged.";
    Bin = 22, "The Recycle Bin", "Windows couldn't move a picture there or bring it back.", "It may be open in another program. Some drives have no Recycle Bin.";
    Move = 23, "Moving a picture to a folder", "Windows didn't allow it, so it stayed where it was.", "Close programs that use it, or check that you may write to that folder.";
    Delete = 24, "Deleting a picture for good", "Windows didn't allow it.", "It may be read-only, or open in another program.";
    Clipboard = 25, "Copying or pasting", "Windows' clipboard didn't work.", "Try again. Another program may have been using it.";
    Drag = 26, "Dragging a picture out of Gazou", "Windows couldn't do it.", "Try again, or copy the picture and paste it.";
    Wallpaper = 27, "Setting the desktop background", "Windows didn't accept the picture.", "Try again, or set it in Windows' settings.";

    RatingsRead = 30, "Your picks and stars", "Windows couldn't read them.", "Open Gazou again. Another program may have been using the file.";
    RatingsDamaged = 31, "Your picks and stars", "The file they're in was damaged, so Gazou began a new one. The damaged one was kept beside it.", "Ask whoever helps you with Gazou before you mark many pictures again.";
    RatingsSave = 32, "Your picks and stars", "They couldn't be saved.", "Check that the disk isn't full.";
    WindowSave = 33, "Remembering the window", "Its size and place couldn't be saved.", "Check that the disk isn't full.";

    Reach = 40, "Looking for updates", "GitHub couldn't be reached.", "Check the internet connection, then try again.";
    Limit = 41, "Looking for updates", "GitHub is limiting this PC for now.", "Try again in an hour.";
    Web = 42, "Updates", "GitHub had a problem.", "It's usually over soon. Try again later.";
    Answer = 43, "Looking for updates", "The answer wasn't what Gazou expected.", "Try again later. If it stays, look on Gazou's GitHub page.";
    Cut = 44, "Updating Gazou", "The download stopped before it was complete.", "Check the internet connection, then try again.";
    Disk = 45, "Updating Gazou", "The update couldn't be saved or read again.", "Check that the disk isn't full. An antivirus may also have taken the file away.";
    Refused = 46, "Updating Gazou", "The download didn't pass a check, so it wasn't used.", "Try again later. If it stays, look on Gazou's GitHub page.";
    SetupStart = 47, "Updating Gazou", "The update's setup couldn't be started.", "Try it again. An antivirus may have stopped it.";

    Shell = 50, "Opening another program or page", "Windows couldn't open it.", "Try again. If it stays, restart the PC.";
}
