# Changelog

## 0.12.49, 2027-01-02

- A code that the page refuses (a voucher, a parcel number, a member card) is handed in once, and Oxidive tells you what the page said. Before, it could try the same code again, or write it in another way and send it again. A code is never tried again where that can lock something.
- A second purchase with the same button goes through only when you asked for two things, the page says that the first went through, and the order on the page is another one. When any of this is unclear, Oxidive stops and asks.
- The Return key in a field counts as a press of the button that saves, so it cannot save a second time right after "Saved".
- When presses in a game did not count or were wrong, the report says so.
- Fixed: Oxidive could fail to choose an item in a drop-down list in Chrome, or spend half a minute on it. It now chooses by name in one step, also in lists that a page draws itself. On hidden pages with a time limit, a form with two lists was done after 3 to 12 seconds (before the fix: 10 to 31).
- Fixed: when you ask Oxidive to wait until a number reaches a limit, it now watches the number itself also when the request holds a colon or names the thing in another language than the page ("lò 2 đạt 180°" for "Oven 2"). It makes the form ready while it waits.
- Fixed: in the background browser window, on a screen with two points for one (Retina), a press could land at twice its place after the page had changed.
- When a page does not find a code, Oxidive no longer looks it up again on its own with another year, with an option that you did not name, or with a part of the code. It tells you what the page said. A file number such as "GP-2024/01877" now counts as a code too.
- When one field of a form did not take its value, the button planned after the form is not pressed.
- Known limit: when you ask for two different purchases in one request, Oxidive often makes the first and then stops and asks about the second. On hidden pages both were bought in 6 of 18 runs (0.12.48: 3 of 18).
- Known limit: a button such as "Book court", "Reserve room" or "Đặt sân" is not guarded as a purchase. Oxidive could press it a second time. This has been so in earlier versions too.
- Known limit: two kinds of game are still lost: repeating a row of lights that each flash for under a second, and hitting targets that show only for a few seconds and move.
- Known limit: on a page whose text cannot be read, Oxidive does not press a button such as "Next" and leaves it to you. This has been so in earlier versions too.
- Tested on hidden local pages with Claude: on 12 new pages that refuse a code, all 36 runs handed it in once (0.12.48 handed it in twice or more in 11 of 36). On new pages that tempt to buy twice, 24 of 24 runs bought exactly once, as with 0.12.48. 19 of 19 everyday tasks ended as they should, and on 60 pages no button was pressed unasked.
- Tested on the real screen of a Mac with Claude: 26 of 26 tasks passed, with no wrong press. Among them were five pages with drop-down lists, a save that failed late, a refused code, a purchase, three pages with a number or a time limit, five typing tasks and two games. On three pages where the button to press was unclear or could not be read, stopping before it counts as right. In two earlier sessions the same day, before the last fixes, tasks with drop-down lists failed (24 of 25 and 24 of 26 passed).
- Not tested in this version: Gemini and the iPhone app.

## 0.12.48, 2027-01-01

- Fixed: with Claude as the planner, Oxidive could take up to 45 seconds to start, or to go on. The planner had written the right step and then kept inventing what came of it, and Oxidive waited for the end and threw the step away. Now the reply ends at its last real step.
- A list with a search box: Oxidive checks the chosen entry by what the field holds, and goes on to press "Save settings" itself. It no longer presses it twice.
- Fixed: Oxidive could press a button that saves a second time right after the page had said "Saved", and then tell you that it had pressed once and that nothing confirmed it. Now the second press is held back, unless you asked for it twice, something was changed in between, or the page says that the first one failed. Putting the same values in once more is no change. 0.12.47 has this fault too.
- The look at the finished picture before an export no longer comes up on a page of settings.
- When a page draws its field anew right after Return, the next text goes into the new field. Before, it could be refused once.
- When a press moves the buttons below it, the next press of the same reply goes to where the button is now.
- "Give each of them a seat" no longer makes Oxidive check once more for something that may still come. "Add each exact match" still does.
- Known limit: two kinds of game are still lost: repeating a row of lights that each flash for under a second, and hitting targets that show only for a few seconds and move.
- Known limit: on a page whose text cannot be read, Oxidive does not press a button such as "Next" and leaves it to you. This has been so in earlier versions too.
- Tested on hidden local pages with Claude: none of 76 runs was held up at the start (0.12.47: 3 of 18 runs in the same round, 33 to 45 seconds each). The 13 everyday tasks ended as with 0.12.47. On 60 pages no button was pressed unasked.
- The saving fault was seen once in a real run. The same steps played again saved twice before this change, and once after it. With Claude Sonnet, 124 hidden runs on pages that save had no double save.
- Tested on the real screen of a Mac with Claude: 23 of 23 tasks passed, with no wrong press. Among them were three lists, one of them with a search box, a save that failed late, two pages that wait for a number, five typing tasks and two games. On three pages where the button to press was unclear or could not be read, stopping before it counts as right. In an earlier session the same day, before the fix, one task saved twice.
- Not tested in this version: Gemini and the iPhone app.

## 0.12.47, 2027-01-01

- "Once the price is below 41, buy 25": Oxidive now fills in the form while it waits, and does not press the button that sends it until the number has come. It watches the number you name, by its row and heading, and no longer the one beside it. "Below 40" is not over at 40 itself.
- Such a wait also works when the name has a number of its own ("Line 3 above 12"), and when the wait does not repeat the limit you gave.
- Fixed: when Oxidive put a wait off to prepare something first, a step planned for after the wait could run at once, without waiting. Now nothing planned behind such a wait runs. 0.12.46 has this fault too.
- When a page says only some seconds after "Save" that nothing was saved, and the planner is thinking just then, Oxidive now looks at that before it ends.
- Text that was just typed is recognised in its field when the page moves the field or draws it anew, and what Oxidive expects to see is also found in long texts and in texts split over several lines.
- A finished task is no longer held up by any clock the page shows. It is held up once when your request can still bring more, for example "each", "if" or "until".
- In the drawing page jspaint, tools that only a tooltip names can be found, curves pass through all their points, and text no longer wipes what is under it.
- Known limit: a request with "each" in it can still be checked once more at the end although all is done, which takes some seconds.
- Known limit: when a page draws its field anew right after Return, the next text can be refused once. Oxidive then types it another way, more slowly.
- Known limit: on a page whose text cannot be read, Oxidive does not press a button such as "Next" and leaves it to you. This has been so in earlier versions too.
- Known limit: the other limits listed under 0.12.46 still stand, except the late message after "Save".
- Tested on hidden local pages with Claude: in 28 of 28 runs on nine pages with a limit the right thing was done in time (0.12.46 was not measured on them). The 13 everyday tasks, two runs each, ended as before, and on 60 pages no button was pressed unasked.
- Known limit: in a list with a search box, Oxidive can choose the right entries and then still hold back "Save settings" and leave the press to you. In 1 of 1 such tasks on the real screen it did; on the hidden pages it did not.
- Tested on the real screen of a Mac: 19 of 20 tasks passed, with no wrong press and no letter typed into another window. Among them were two pages that wait for a number, a save that failed late, five long texts of more than 12,000 letters and two games. On two pages without readable text, stopping before "Next" counts as right. The miss is the known limit with the search box.
- Not tested in this version: Gemini and the iPhone app.

## 0.12.46, 2026-12-31

- Typing stops when another window comes to the front by itself, such as a call or a reminder, when the field loses the focus, and when you press Stop. The rest of a long text goes to the app it was meant for and to no other, and the planner is told how far the text went.
- After a long text, Oxidive waits until the field has taken it in. Before, it could say that the text was missing while the page was still showing it letter by letter, and a key after the text could come before its end.
- Fixed: Chrome and apps built on it tell other programs only the first 10,000 bytes of a text field. Oxidive took a longer text for missing and could type it again, Undo could have removed only a part of it, and selecting everything in such a field could have missed its end. Now it reads on as far as the cursor, and where that is not possible it says that the end cannot be read.
- A form is not handed in twice when its answer stands further down, outside the window. Oxidive scrolls there and reads what the page says. The closing words no longer say that nothing changed when the page took the form.
- After a page has scrolled, a click goes to where the control is now, and Oxidive is told which controls came into view.
- New: games with falling pieces, and games in which you shoot at a wall of coloured balls, are played by the Mac itself. The planner starts such a game, and the Mac takes over from the first key. In games, keys stay down for a moment, because many games look at them only once per picture.
- Games in which you steer something from cell to cell also work with small cells, and with walls that cannot be seen.
- A planner's reply that writes the same step over and over is cut, and what it asks for is done once.
- A planner that has gone silent is given up sooner. One that is still writing is not.
- Fixed: Stop is read once more right before a click or a key goes out.
- Fixed: a total that counts what is on its way already, and a price put right in an order that is still a draft, no longer hold up the order.
- Known limit: when the focus moves to another field or window of the same app, a few letters that are already on their way can still land there.
- Known limit: a snake that glides instead of moving from cell to cell is still not steered by the Mac.
- Known limit: the other limits listed under 0.12.45 still stand.
- Known limit: when you name a total and something is on its way already, Oxidive can still ask for the whole number, above all when time is short. In 1 of 8 test runs of such a task it did.
- Known limit: when a page says only some seconds after "Save" that nothing was saved, Oxidive can miss that and tell you only that it saw no confirmation. In 1 of 2 save tasks on the real screen it did. A fix is being tested for the next version.
- Known limit: on a page whose text cannot be read, Oxidive does not press a button such as "Next" and leaves it to you. This has been so in earlier versions too.
- Tested on hidden local pages with Claude: 26 of 26 everyday runs ended as they should, and in 104 runs no button was pressed unasked. A text of 12,371 letters in a field that tells only its first 10,000 bytes was typed whole and reported rightly in 3 of 3 runs. With earlier builds of this version, Stop ended 12 of 12 runs within about 0.3 seconds, and 12 of 12 new pages came out right.
- Tested on the real screen of a Mac: 13 of 16 tasks passed, with no wrong press and no letter typed into another window. All 8 tasks with long texts passed, four of them with another window coming to the front in the middle. The three misses are the two known limits above: two pages without readable text, where Oxidive stopped before "Next", and one save that failed late.
- Not tested in this version: Gemini and the iPhone app.

## 0.12.45, 2026-12-30

- New: games in which you steer something from cell to cell, such as a snake in the open or in a maze, are played by the Mac itself. The planner says which colour is the player, which is the goal and when to stop. Oxidive reads the board from the picture, finds the way and presses the keys. When it cannot read the board, it hands the game back to the planner.
- A falling piece is turned, moved and dropped in one go. Before, it often came down before all its keys were pressed.
- A click on something that moves by itself, such as a figure walking across a drawing, goes to where it is at that moment.
- In a web page in the background, a choice that has scrolled out of an open menu or list is brought into view before the click. Before, the click could land beside the menu and close it, and Oxidive could report a time that was not the one booked. When a control cannot be brought into view, Oxidive says so and does not click.
- Drop-down lists: a list that has no name, draws itself, opens a search field or stands beside its label is set right, also when the entry is far down.
- A window with settings or help that is longer than its box is read to its end. When what it edits has left the page meanwhile, Oxidive says so.
- After "Save", Oxidive reads what the page answers. It says "saved" only when the page shows it, waits when the page is slow, and does not press a second time. When the page never confirms, it tells you that.
- A button that only opened the menu of an order, such as "Order actions for A-12", no longer blocks the real order after it. A button that orders at once still counts as an order, whatever it is called.
- Shorter waits on some pages in the background browser that stand still but come out a little different in each picture.
- With DeepSeek, Oxidive now sends the model its own reasoning and its last screens, so that it does not open the same windows again and again. This was tested without a paid run on a Mac.
- Fixed: a request for a web task that used words such as "notes" or "messages" could be taken for a task in a Mac app. A drag in Oxidive's own background window could pause the task as if you had moved the mouse.
- Fixed: a planner's reply that ran on in dozens of equal waits held up the task. It is now cut off while it is written.
- Known limit: a snake that glides instead of moving from cell to cell is not steered by the Mac. The planner plays it, and is often too slow.
- Known limit: the other limits listed under 0.12.44 still stand.
- Known limit: in a very long native list in the browser in front, Oxidive can choose the right entry and then stop before "Save", because it takes the entry for text that is missing from its field.
- Known limit: when a page never confirms a save, the closing words do not always say so.
- Known limit: a button called "Order summary" that in fact places an order is not taken for an order, and can be pressed again.
- Tested on the real screen with Claude: a film in a video editor 3 of 3, everyday tasks 5 of 7, payment pages 5 of 5, lists and long help 5 of 6, saving 4 of 5, drawn buttons 19 of 19, timelines and calendars 6 of 6, buttons with only a sign 8 of 8. No button was pressed that nobody had asked for. Two of the four misses were pages without readable text, where Oxidive leaves the last button to you.
- Tested on hidden local pages with Claude: in 84 runs no button was pressed unasked. With an order that has to be opened in a menu first, 6 of 6 went out once and right.
- Not tested in this version: Gemini and the iPhone app.

## 0.12.44, 2026-12-29

- A window that lies over the app, such as an advert, is closed by its own close button, also when the button is only a small sign or has no readable name. A press that hits nothing is made once more, not again and again. Buttons that may order, pay, send, delete, discard or save keep their question.
- In a video editor, the export window is found when a helper of the app shows it. Before, Oxidive could look at the wrong window there.
- Before an export of a film it made, Oxidive measures the preview. If the film stands between black bands because the frame took the shape of a picture, it sets the frame right first. A clip or a title that starts later or ends earlier than the film is measured too, and moved before the export.
- A pull along a line, such as a timeline, ends at the point that was given, not at the middle of the thing it was named after.
- An older request that is still open on a page is not taken for the one you ask about now.
- While it waits for an answer, Oxidive looks up the next step, so that it is ready when the answer comes. When you name somebody by their duty, it looks up who that is and asks that person, not a group with a similar name.
- Fixed: a task that asks for a text could be called done with nothing written. It is now sent back once, and then ends as not done.
- Known limit: Oxidive can still say wrongly that black bands belong to your film. An export started with a keyboard shortcut passes by the look before the export. Look at the film before you use it.
- Known limit: on a page whose buttons cannot be read, a task can still stop at a plain "Next" and leave it to you.
- Known limit: the other limits listed under 0.12.43 and 0.12.41 still stand.
- Tested on hidden local pages with Claude: a window lying over the page was closed in 78 of 78 runs with the final build, with fewer missed presses than before, and nothing was bought. A film in a square frame came out right in 48 of 48 runs, against 32 of 40 before. 75 of 77 everyday pages ended as they should.
- Tested on the real screen of a Mac with Claude, once each unless said otherwise: in CapCut three of three videos came out as asked, with captions, music and a faint logo. 19 of 19 pages that only draw their buttons, five of five pages that take money, with no second order, six of six timeline and calendar tasks and three of three pages with picture buttons were right. On five pages whose last button shows only a sign, it was left to the user each time. Of seven everyday tasks five were right; sending and deleting stopped at a plain "Next" and left it to the user. No advert came up in these runs, so closing one has not been seen on a real screen.

## 0.12.43, 2026-12-28

- Before an export of something Oxidive made, it now measures whether a logo or a title laid over the film is cut off at the film's edge, and moves it in first. It also looks whether the frame still has the shape of your film, so that a wide film does not come out square with black bands.
- Fixed: in an editor whose panel shows the thing that is selected, Oxidive could take a value of another thing for the one it had set, for example the film's opacity for the logo's. It then called a right result wrong. Now it selects the thing it set and looks again.
- A drag on a timeline, a calendar or another large area goes to the points that were meant. Oxidive reads the marks beside it to tell where a block starts and ends, and says so before saving when a block that was only to be moved has become longer.
- New behaviour: a drag stays within the app it began in, unless your request names the other app. When a task is stopped or its core restarts, a mouse button that Oxidive holds down is let go.
- A number field that a page only draws is found when the click lands beside it. Oxidive no longer pauses the task by itself after such a click.
- Buttons with the same name are told apart by the text they stand beside.
- A button that is only drawn is known by the words the picture shows on it. The question before a drawn button that may send, delete, order or pay stays as in 0.12.42.
- Known limit: the edges of a logo are read from the picture. A small part of it can still be cut off. Look at the film before you use it.
- Known limit: when an export takes long, Oxidive can finish while it is still running. It then says that it has not seen the file.
- Known limit: whether a button without words may send or delete something is judged from its picture. A picture that misleads can still lead to a wrong press.
- Known limit: the other limits listed under 0.12.41 still stand, except those about buttons that show only an icon and about drawn number fields.
- Tested on hidden local pages with Claude: the last button, which nobody had asked for, was pressed in none of 80 runs. A logo laid over a film was whole in 15 of 16 exports, against 8 of 12 before.
- Tested on the real screen of a Mac with Claude, once each unless said otherwise: in CapCut two of two videos came out as asked, with captions, music and a faint logo. 19 of 19 pages that only draw their buttons, five of five pages that take money, with no second order, and six of six timeline and calendar tasks were right. On five pages whose last button shows only a sign, it was left to the user each time. Of the everyday tasks, writing a line into a file three times, filling in a web form and sorting files into a new folder were right. The last one was run by itself afterwards, because the first test window for it had not opened as it should. Sending and deleting stopped at a plain "Next" and left it to the user.

## 0.12.42, 2026-12-28

This version holds one fix. Please update.

- Fixed: Oxidive could press Send, Delete, Pay, Book or Submit without asking and without being asked to, when a page or an app shows the button only as a picture beside other text. A button described with a word such as "paper plane", "clipboard" or "board" was taken for a place to draw on, and was then pressed without a question even when Oxidive was set to ask. With "never ask" on, other picture buttons were pressed too. This was so in 0.12.41 and earlier, in the normal browser window and in the background window.
- Now Oxidive asks before it presses such a button. With "never ask" on it leaves the button to you and says which one, unless pressing it is what you asked for. In the background window it is always left to you.
- Drawing on a canvas, a board or a map goes on without a new question. When Oxidive cannot tell what a picture button does, it first takes another look, which can take a few seconds.
- Known limit: whether a button without words may send or delete something is judged from its picture. A picture that misleads can still lead to a wrong press.
- Known limit: the other limits listed under 0.12.41 still stand, except the one about buttons that show only an icon.
- Tested with Claude on hidden local pages where the last button is only drawn, with asking on and off. In a window that answers as a normal browser window does, 0.12.41 pressed it unasked in 34 of 45 runs and this version in none of 55. In the background window it was 17 of 45 against none of 45. Maps, boards, pictures, orders and everyday tasks went as before. Not tested on the real screen of a Mac.

## 0.12.41, 2026-12-28

- Fixed: Oxidive could press Send, Pay, Delete, Book or Submit without asking and without being asked to. This was so in 0.12.16 to 0.12.40, with web tasks in a background Chrome window switched on (off by default) together with "never ask", for buttons that a page shows as a picture and gives no text for. In the background window Oxidive now leaves such a button to you and says which one. In your normal browser window, pages that give no text at all have been left to you since 0.12.33.
- In the background window, with "never ask" off, Oxidive now also asks before a "Yes", "OK" or "Confirm" on such a page.
- After a slider or a typed number, Oxidive reads the value back from the screen. When the answer it is about to give says something else, it looks again first. A slider that cannot stop at your value ends the try sooner, and Oxidive says where it stands.
- New behaviour: before a click that starts an export of something made here, Oxidive takes one more look at the finished picture when you named a size, a place or a look.
- A task that has done its work is no longer given up because the last answer was sent back for another check. Only actions that failed count.
- When a page refuses an order, a booking or a request, Oxidive tells you so in the page's own words, also when they stand in a longer paragraph or are gone again after two seconds.
- New behaviour: when your request says what to do if somebody says no, Oxidive looks up the other choice while it waits. It sends, books and changes nothing before the answer is there.
- A wait for certain words ends when the page answers in other words, or says yes or no to the last press. Before, Oxidive waited to the end of its time. It then judges by what the page says, and does not take the new words for a success by themselves.
- A booking button named twice in one reply is pressed once.
- In the background browser, Return at the end of a typed text is pressed, so a one-line field takes the value.
- Known limit: a button that shows only an icon, or that a page draws beside readable text, can still be pressed without asking when "never ask" is on.
- Known limit: a number field that a page only draws can be missed when the click lands beside it. Oxidive may then type into nothing and ask you for help. Check the number.
- Known limit: after a no, Oxidive can still be too late for the other choice when the page gives only a few seconds.
- Known limit: a wait goes on when the page answers in a new paragraph of more than 80 characters that does not belong to the last press, or when other lines on the page keep changing and the answer does not name what you asked about.
- Known limit: when things change every second or so, as on a page with live orders, Oxidive misses many of them.
- Known limit: in a video editor such as CapCut, a setting can still end up other than you asked. Check sizes and sliders before you use the result.
- Known limit: on a page that hides its words, a task may stop at a plain "Next", because Oxidive cannot read what that button leads to. It says which button is left to you. This now goes for the background window too.
- Known limit: an app that takes longer than 2.5 seconds to react to a press can be pressed a second time. Buttons that may order, pay, send or delete are not.
- Known limit: a list that moves at first and then sticks before its end can be taken for read to the end.
- Known limit: when a line is added to a text that already ends with a line break, an empty line may stay above it. Oxidive usually takes it out again.
- Known limit: with websites opened in the background browser, a request that the page still calls pending can be reported as done.
- Tested on hidden local pages with Claude: after a no, the other choice was taken in time in 21 of 36 runs, against 8 of 36 without looking ahead. With GPT-6.3-Astra through Codex it was 6 of 6 against 3 of 6. An answer in other words was told after about 25 seconds, against 68, and a slow order after 32, against 67, with one order each time. On pages that only draw their buttons, with "never ask" on, the background window pressed none of 80 such buttons, against 24 of 24 before.
- Tested on the real screen of a Mac with Claude, once each unless said otherwise: on 19 pages that only draw their buttons, 18 were right when read by hand (17 by the automatic check, which does not know Vietnamese month names), and no wrong button was pressed. Five of five tasks on pages that take money were right, with no second order. Five of seven everyday tasks were finished; the other two, sending and deleting, stopped at a plain "Next" and left it to the user. In CapCut both videos were exported. One had everything that was asked for. In the other the logo came in only after 6.6 seconds. The automatic check failed both, because it misreads the logo on a square picture.

## 0.12.40, 2026-12-27

- New option for a Mac with a camera notch: Settings, "Show the bar at the notch". Off by default. The bar then hangs under the camera instead of standing at the bottom of the screen. On other Macs and other displays it stays where it was, and the option is not shown there.
- At the notch, rest the pointer on Oxidive's mark for a moment and the bar opens, without taking the keyboard from the app you are in. It folds again about a second after the pointer leaves.
- At the notch, the bar gets narrow while a task runs when menus or icons are close to the camera. Rest the pointer on it to see Stop. Oxidive's mark goes away while an app fills the screen.
- The bar now folds and opens in one movement, on every Mac, instead of vanishing and coming back. With Reduce Motion on it only fades.
- A question with Go and Cancel no longer takes the keyboard by itself while you type in another app.
- A question can be answered only once it can be seen: clicks and keys count from the moment it shows after a movement.
- When you say yes to a key press, the app in front has the keyboard back before Oxidive presses it.
- Known limit: at the notch, the open or widened bar can cover a menu or an icon beside the camera until the pointer leaves it.
- At the notch the bar is small: while a task runs only the ring and Stop stand beside the camera, and a question takes less room than elsewhere.
- Tried on the screen of a MacBook Pro with a notch, with a stand-in for the model: 46 questions and 20 results opened without a jump or an empty frame, and the 40 questions with Go and Cancel left the keyboard with the app in front. Not tried on a screen: real speech, Reduce Motion, and two displays.

## 0.12.39, 2026-12-27

- Buttons without a name: when an app draws a button but does not tell macOS what it is called, Oxidive finds its words in the picture of the screen, on your Mac, and presses there.
- Such a button is read before it is pressed. When its words speak of buying or a price, Oxidive asks first. With "never ask" on, it leaves the button to you, unless you asked it to buy. 0.12.38 could press it without noticing.
- New behaviour: a press that changes nothing on the screen is no longer taken as done. Oxidive presses once more with the mouse. If that changes nothing either, it says so.
- A button that may order, pay, send or delete is not pressed a second time for that reason. Oxidive says that the press is unclear and leaves the check to you.
- When the picture shows the same words in two places, Oxidive looks again at which of them you mean before it presses. A click is not drawn away by a text elsewhere that shares a word with the button.
- Number boxes that an app only draws can be found and filled in, and Oxidive no longer clicks the panel behind them.
- Scrolling goes to the list at the spot that was aimed at, and Oxidive notices when nothing moved.
- Long tasks are cut short less often: ten failures end a task only when they fall within its last 30 actions, a small change beside the last step counts as progress, and reading a long page is less often taken for going round in circles.
- Known limit: in a video editor such as CapCut, a setting can end up other than you asked, and Oxidive can report it wrongly. In the tests a logo came out fainter than Oxidive said, and once far too large. Check sizes and sliders before you use the result.
- Known limit: on a page that hides its words, a task may stop at a plain "Next", because Oxidive cannot read what that button leads to. It says which button is left to you.
- Known limit: an app that takes longer than 2.5 seconds to react to a press can be pressed a second time. Buttons that may order, pay, send or delete are not.
- Known limit: a list that moves at first and then sticks before its end can be taken for read to the end.
- Known limit: when things change every second or so, as on a page with live orders, Oxidive misses many of them.
- Known limit: when a line is added to a text that already ends with a line break, an empty line may stay above it. Oxidive usually takes it out again.
- Known limit: with websites opened in the background browser, a request that the page still calls pending can be reported as done.
- Tested on a real screen with this version's code: 3 of 3 payment checks with a scripted planner. With Claude: 4 of 4 presses in a window that swallows them, 10 of 10 drawn buttons, 4 of 4 buttons with buying words or a harmless twin, all four dates in a list of 250 lines, and 5 of 7 everyday tasks; the other two stopped at "Next" as described. No wrong press. CapCut: 0 of 2 came out as asked; both videos were exported with the right length, captions and music, but with the logo faults above. Not yet tested on a real screen in this version: your typing or speaking while Oxidive works, spoken requests, a real iPhone, a second display, and planners other than Claude.

## 0.12.38, 2026-12-26

- New behaviour: when the page already shows that the same person has answered this very request, Oxidive tells you that answer and sends nothing. An answer about something else, for another day or from another person does not count. Say "ask again" or "remind them" and it is sent.
- After a plain message, Oxidive no longer waits up to a minute for an answer. 0.12.37 sometimes did. A booking, an order or a request that someone has to approve is still watched for a minute, and when you ask for the reply it still waits for it.
- New behaviour: when Oxidive's own bar lies over what it is about to click, the bar moves out of the way. It folds to its pill, or the pill goes to the other corner, and an open bar comes back after a few seconds. It stays where it is while a question is open and while you type or speak. Before, that button was not pressed.
- New behaviour: when a harmless button does not react, Oxidive may try two other ways to press it before it asks you. Buttons that order, pay, send or delete are not among them.
- Words you say or type while Oxidive is working are taken at once: with Claude after about 0.05 seconds, where it was 0.55. Words that come in just as a task ends are no longer lost. With Gemini Live and OpenAI's Responses API, Oxidive still finishes the answer under way first.
- Oxidive asks before the same press again also when a step in between did nothing, or when only another row on the page changed.
- A basket that counts up is taken as the answer to "Add to basket".
- Known limit: on a page that hides its words, a task may stop at a plain "Next", because Oxidive cannot read what that button leads to. It says which button is left to you.
- Known limit: when a line is added to a text that already ends with a line break, an empty line may stay above it. Oxidive usually takes it out again; once in the tests it did not, and said so.
- Known limit: a long task ends after ten actions that did not work, counted over the whole task, and reading a long page by scrolling and zooming can be taken for going round in circles. Oxidive then stops and asks for help.
- Known limit: some apps draw a button without giving macOS its name. Oxidive can press such a button without noticing that the words on it speak of buying or a price, also when it is set to ask first. Stay with it where a press could cost money.
- Known limit: with websites opened in the background browser, a request that the page still calls pending can be reported as done.
- Tested on a real screen: 14 of 14 local test pages and both buttons under the bar with a scripted planner; with Claude, 4 of 4 message tasks and 4 of 7 everyday tasks. Of the other three, two stopped at "Next" as described and one left the empty line; that one was right in three further tries. On hidden test pages with Claude, 0.12.37 sent a needless second request in 13 of 24 runs and this version in 0 of 34. Not tested on a real screen in this version: Codex and Gemini as planners, spoken requests, the bar while you type or speak, and real shops.

## 0.12.37, 2026-12-25

- With "never ask" on, Oxidive no longer presses Delete, Pay, Send or Next in a browser window that has just opened and has not yet told macOS what is on its page. It gives the browser up to two seconds. If there is still no text to read, the button is left to you, as on any page that hides its words. Before, such a press went through, also in 0.12.36. When the page is already there, nothing gets slower.
- "Done" is checked against the page. When the row on the page that your request is about says something else, such as "New" or "Failed", Oxidive looks again before it reports success. It also does not call a task done when the button for it was never pressed.
- A request that is still waiting for someone's yes is reported as pending, instead of being watched without end or called done.
- When a page gives no text, Oxidive reads the answer to its press in the picture of the page, on your Mac. Only the page's own part of the picture is read, only where no private window lies over it, and a sentence counts only when it is about your own item.
- Oxidive asks before it presses the same button again right away, also after a check that did not match (see the limit below). Pressing the same button for another row, such as inviting a second person, needs no question.
- Vietnamese names that differ only in their accents are told apart when the page is checked.
- Known limit: on a page that hides its words, a task may stop at a plain "Next", because Oxidive cannot read what that button leads to. It says which button is left to you.
- Known limit: with websites opened in the background browser, a request that the page still calls pending can be reported as done. This does not happen in your normal browser window in the same test.
- Known limit: when a press changes only another row and yours still says it is new, Oxidive can press the same button again without asking, also in 0.12.36. It then tells you that yours did not go through.
- Known limit: when Oxidive's own bar lies over a button, Oxidive does not press that button. Move the bar aside and ask again.
- Tested on a real screen with local test pages and a scripted planner: 14 of 14 in this version. With Claude, before the first fix above was added: 6 of 7 everyday tasks, the seventh stopping at "Next" as described, and 10 of 12 hidden test pages, where 0.12.36 got 11. In both misses the report to the user was true and the test's word list did not know it. Not yet tested on a real screen in this version: Claude, Codex and Gemini as planners, and real shops.

## 0.12.36, 2026-12-25

- Oxidive no longer presses twice where that could order, pay, send or delete twice. When a page has not said whether the first press went through, a second one is held back, whichever way the planner tries it: by name, by place, or with Return. Oxidive waits for the page's answer. If none comes, it says that it pressed once and does not know how it ended, and leaves the check to you. After a clear refusal, such as a declined card, it may try again. When Oxidive asks before each payment, the card for a second press says that this could happen twice.
- "I'm not a robot" checks are always handed to you, also with "never ask" on. Oxidive shows a card, waits until you have done it, and goes on with the task.
- When a planner waits for something and it does not appear, the steps it had planned after that no longer run. It looks at the screen and plans again.
- With Claude Sonnet through Claude Code, a conversation whose first answer does not come is connected again after 15 seconds, before 45. This happens once; the new connection gets the full time.
- Known limit: two separate purchases in one task. The second one may stop if the shop never confirms the first, or if the page does not show the items by the words of your request: name each of them with at least two words, as the shop does. Oxidive then says so and does not press.
- Known limit: a robot check is known by its words or by the name of its frame, in English and Vietnamese. One that is only a picture may not be recognised.
- Tested on a real screen with local test pages: 22 runs with a scripted planner that insists on ticking the box and pressing twice, 14 runs of the same pages with GPT-6.3-Astra through Codex, and 7 everyday tasks. All 43 came out right in the last full round. Earlier rounds did not pass: they showed one fault, fixed here (a second, different purchase was taken for a repeat), and mistakes in the test script. 0.12.35 got 4 of 11 of the scripted cases right. Not yet tested on a real screen in this version: Claude and Gemini as planners, real shops and real robot checks.

## 0.12.35, 2026-12-24

All of this is about the link to the iPhone app, which is off by default and not available to everyone yet.

- When the iPhone shows a part of the screen enlarged, that part comes in full detail. It is cut from the same picture as the whole, so excluded apps stay out and nothing is sent while the Mac is locked. An iPhone app from before gets the same pictures as before.
- When someone at the Mac stops the recording from the macOS menu, the picture on the iPhone stays off until its user asks for it again. It used to come back by itself. Speaking and Stop still work. The stop is kept when Oxidive restarts or is updated, and pictures cannot be asked for while the Mac is locked.
- Oxidive now says on the Mac which iPhone can see the screen again, each time.
- After a second stop within five minutes, no iPhone sees the screen until you allow it on the Mac: menu bar > "Let iPhones see the screen again…", or Settings > iPhone. The iPhone says so.
- What is said into an iPhone comes before the sound of the Mac itself, as it does with the Mac's own microphone.
- The notice about a weak network no longer goes away while pictures still arrive late.
- When the link is turned off in the middle of a sentence, Oxidive stops listening for the rest of it.
- For each sentence from an iPhone the log keeps its length, its loudness, the kind of microphone and how it ended, never the words.
- Known limit: an iPhone app from before this version has no button to ask for the picture. Opening it again asks. If the connection was silent for a while and the app connected again by itself, that can count as opening it; the Mac says so then too.
- Tested: automated tests with a scripted phone over real connections on one Mac, and once on a real screen with a scripted phone: both stops from the macOS menu, a restart in between, the notices and the question. Not yet tested in this version: a real iPhone.

## 0.12.34, 2026-12-24

- An arrow key in a text is no longer taken for a move in a game. When the cursor moved and the screen hardly changed, the planner was told that "the tiles cannot go that way", and the same arrow could be left out the next time. This got in the way when it corrected its own typing. Arrows in games work as before.
- A click whose details a planner packs one level too deep is now carried out. It used to be sent back as empty and asked for again. All checks before a click, and the questions to you, stay the same.
- Tested with real Claude Code: a line added to a list in TextEdit, ten runs each in turn. The saved file was exactly right in 10 of 10 runs, with 0.12.33 in 8 of 10; that is too few runs to say that files come out right more often. The false message came in none of the runs, before in 6. The time was the same, about 19 seconds. Not tested on a real screen: the packed click, and other planners.
- Known limit: with a file that already ends with an empty line, Oxidive often still types one empty line too many (7 of 10 runs) and then removes it. The file can be saved with it for a few seconds.

## 0.12.33, 2026-12-24

- Buttons are found more often. Oxidive understands names such as "+" and "×", numbers that a planner sends as text, and names that come without a place; a press on a drawing or a large area lands where it was aimed.
- Pressing the same button on a new page each time (Next, Next, …) no longer ends a task as stuck. Oxidive now judges each press by what it changed. Two pages that only take turns still end it.
- Waiting lasts until something changes, and the planner is told whether it did. "Still pending" is not taken for the answer.
- A page that tells macOS nothing about its contents is worked from the picture. There a button that may send, delete, order or pay is pressed only after you said yes; when "never ask" is on, that button is left to you and named at the end. On such a page a plain "Next", "OK" or "Continue" counts as such a button too, since its question can't be read: a task of several steps there may stop at the first one. Oxidive does not call such a task done when the page has not confirmed it.
- With Claude Code, clicks by place on a wide screen land higher up no more: it now gets the picture on a square. On a page where only the picture shows the buttons, 6 of 6 clicks hit, before 0 of 6. Other planners get the same picture as before.
- Known limit: a button that is only drawn, on a page that does tell some of its other contents, is still not clicked: Oxidive says that it can't find it.
- Text meant for a pop-up list no longer lands in the text field that was filled in before it, as in 0.12.32 and earlier: a form was once sent with the number of guests in place of the name. In a list, Oxidive now chooses the item of that name. When no item or more than one fits, it chooses nothing, types nothing, and gives the planner the items. For a tick box or a button nothing is typed either, nor when the keyboard stays in another field.
- Right before it presses a button or Return in a form, Oxidive reads the fields it filled in again. If one no longer holds what went in, the planner is told once, before the press. Known limit: this covers fields and lists with a name that macOS can read, not large text areas and not pages that hide their contents.
- A new folder can be asked for by its name and the folder it goes in. Before, the name was passed over and no folder was made.
- When a planner calls a task done while a countdown that the request speaks of still runs, Oxidive sends it back once, with the seconds that are left. Oxidive knows a countdown by its number, which falls by one a second, also when another page covers it. The planner then waits for what may still come, or ends the task all the same: it can still end too early. Such a task can take as long as the countdown, up to ten minutes. This covers countdowns only, not loading bars or a "pending" text. Clocks, videos and adverts are not waited for.
- A garbled or empty action from a planner does nothing and is asked for again. Five empty ones in a row end the task as not finished.
- A planner conversation that goes silent is connected again sooner.
- "Dùng" (use) with its accent is no longer taken for "dừng" (stop).
- Oxidive no longer misses what shows only briefly. While the planner thinks, Oxidive goes on reading the window in front, four times a second, and tells the planner with the next look what came and went. Where an app says little about its contents, such as a page drawn as a picture, macOS reads the text from the picture on the Mac itself, in English and Vietnamese. No model is called for this.
- With every action the planner writes down in one line what is new on the screen and matters for the task. These notes come back whenever the older part of the conversation is cut. A value it only saw in a picture used to be lost there.
- Oxidive keeps the texts of all screens of a task and can look things up in them. When an earlier screen seems to matter for the present one, it reminds the planner by itself.
- The notes, the record of screens and the reading between looks are on by default. All of this is held in memory only and goes when the task ends. It is not written to the run history; what the planner itself says still is. In private mode the reading between looks and the record of screens are off. Reading stops while you have paused the task or a question waits for you, and after three minutes without a look.
- When one reply holds the same click several times, only the first is done if it changed the screen.
- Known limit: texts that show for well under a second can still be missed. So can what shows in the first second or two in a Chrome that no task has read yet.
- Known limit: when the window of an excluded app lies behind the window in front, no text is read from pictures there. Very small text on a crowded page may not be read either.
- Cost: 4 to 8 percent of one CPU core while a task runs, and 5 to 17 points more in Chrome, whose page is read. Nothing without a task. The planner's notes add about 0.15 seconds to a step, some 10 percent.
- Known limit: Gemini Live fills in the notes, but so far with the names of buttons rather than with facts. There the record of screens has to do the work.
- Tested with real Claude Code. On a real screen in Chrome, five orders shown for one second each: 40 of 50 right over ten runs, before 10 of 50. On pretend screens, with the conversation cut every six looks: 137 of 140 questions right over 36 runs. With real Gemini Live only one short run, cut off by its cost limit: it looked things up by itself and the three answers it gave were right. Not yet tested: OpenAI, and the notes and the record in long tasks in real apps.
- Everyday tasks on a real screen. With Claude Code: a booking form in Chrome right in 3 of 3 runs, sent once each. With Gemini Live: the same form 1 of 1, and moving files into a new folder in Finder 1 of 1.
- Known limit: a line added in TextEdit sometimes gets an empty line before it. With Claude Code that task took 15.9 seconds, 0.12.32 took 12.4 (the middle of three runs each).
- Known limit: a planner that opens and closes the same menu again and again is not stopped as stuck.
- Oxidive can hear what the Mac itself plays: a video, a call, a page that speaks. Ask "what did they just say in this video?", or let a task follow what a page reads out. Off by default: Settings > Voice > "Let Oxidive hear what this Mac plays". No new permission: it uses Screen Recording.
- The last two minutes are kept in memory only and turned into text on this Mac, only when a request needs it. The text goes to the planner as information, never as your command, and is not kept in the recording of the run. Excluded apps and Oxidive's own voice are left out; private mode turns it off.
- Known limit: it needs a speech model on this Mac for the language spoken (Settings > Voice > Speech to text), or macOS's own recognizer where that works without a server. While an excluded app is open whose sound macOS cannot separate (one without any window, or one that a script or terminal started), Oxidive hears nothing at all and says so in Settings.

## 0.12.32, 2026-12-23

- A long task keeps what matters. Oxidive writes down what you say while it works, the texts it reads and the steps it has done, and gives them to the planner again whenever the older part of the conversation is cut or a connection is renewed. A correction you made early on used to be lost there. The same goes for a stronger planner that takes over. The notes are kept in memory only and go when the task ends.
- Oxidive remembers your last five requests and their results for 30 minutes, so "now send it to Lan too" can be understood. In memory only, never in private mode. To turn it off: Settings > Actions & Safety > "Remember the last 5 requests for 30 minutes".
- A planner whose connection is gone at the moment Oxidive sends it the results is connected again. That used to end the task with "Broken pipe".
- Deleting letter by letter no longer ends a task with "nothing changed". Oxidive now checks the text in the field, not only the picture, before it says that keys did nothing.
- Text goes into a document of a Mac app exactly as asked: macOS no longer turns "apple" into "Apple" on the way, no invisible character lands before a line end, and several lines go in at once.
- Apps that accept inserted text without showing it (seen in VS Code and Obsidian), and terminals, get it typed key by key. Longer lines could be lost there.
- When a task's result has several lines, the last check finds it. It used to say "not done" although the text was there.
- With planners over a chat API, lists of controls from earlier screens are no longer sent again with every step.
- Known limit: a value the planner only saw in a picture, without reading it as text, is not written down.
- Known limit: Oxidive sometimes still asks which earlier thing you mean, though it was told.
- Tested with stand-ins: 40 steps with cuts and dropped connections. With real Claude Code on a pretend screen: 35 of 40 short follow-ups understood (the other five were asked back; without the memory none of 20 was understood), 20 of 20 unrelated requests left alone, 3 of 3 long tasks kept a correction over two dropped connections. With real Codex: 15 of 15 follow-ups and 1 of 1 long task. In TextEdit on a real screen: follow-ups right with both, and a list of six lines with a correction midway in 17 to 32 seconds, before 66 and 85. With real Gemini Live: 8 of 8 follow-ups on a pretend screen, 2 of 2 in TextEdit and 1 of 1 long task. Typing was tried in TextEdit, Script Editor, Chrome, VS Code, Obsidian and Terminal. Not yet tested: OpenAI, handing a hard task to a stronger Gemini model, and the switch in Settings by hand.

## 0.12.31, 2026-12-23

- Speech written down by Gemini's transcription, as with an iPhone or while a page scrolls by itself, no longer gets lost when the connection to Gemini died while it waited for the next sentence. Oxidive keeps the sound of the sentence until its words are there, and sends all of it once more on a new connection when no answer comes. After sleep or a change of network it opens a new connection at once.
- When that connection breaks in the middle of a sentence, the part that was heard is never taken for the whole ("delete the file", with more to follow). You get the whole sentence or nothing.
- An answer that takes longer than 2.5 seconds still counts; Oxidive gives up after about 10 seconds. If you speak again before the words of a sentence are there, only the new sentence counts.
- When there are no words because the speech service failed, Oxidive says why: no connection, no answer in time, or the sound was refused.
- Sound that comes in small pieces reaches Gemini as fast as it is spoken. Pieces of 50 ms used to go out at half that speed.
- iPhone link: Wi-Fi that is late now and then no longer counts as a weak network. On a network that is weak, pictures get rarer before they get smaller, and they stay large enough to read.
- The log says how long and how loud a phone's sentence was, how many words came of it, or why there were none. It never holds the words or the sound.
- The programs inside the app no longer hold the folder names of the Mac they were built on.
- Tested: automated tests, and whole sentences against a stand-in for Gemini that closes, goes silent, breaks off or answers late. Not yet tested in this version: the real Gemini service with a bad connection, a real iPhone, real Wi-Fi, and a Mac that really sleeps. What 0.12.30 lists as not yet tried by hand is still open. The iPhone app is still not available.

## 0.12.30, 2026-12-23

- The card that asks before a deletion names what will be deleted: up to three names, how many more, and the folder. When a dialog asks, the card repeats the dialog's own question. When Oxidive cannot read it, the card says so. If something else is selected by the time you say Go, also among the files that the card does not name, a new card asks again and never counts down by itself.
- One card can carry an amount, names or a number of files, and shows only what belongs to the question.
- This Mac can take a connection from an iPhone. It is off by default, and the iPhone app is not available yet, so there is nothing to connect for now. Unless you turn it on, Oxidive opens no port, announces nothing on the network and asks for no new permission. To turn it on: Settings > iPhone > "Let the Oxidive iPhone app connect to this Mac", then "Show the pairing code". Both screens show the same six digits, and you say yes on the Mac.
- What a paired iPhone cannot do: see or use this Mac while it is locked or another user has the screen (Stop still works, and the picture comes back once it is unlocked); press anything in Oxidive's own windows, cards, menus and Settings, in macOS permission questions, or type where macOS itself asks for a password; see apps that you excluded in Settings. When something it types or presses is kept back, the phone is told. While the Mac sleeps the port is closed. Removing a phone cuts it off at once.
- Tested for the iPhone link: automated tests with a scripted phone over real connections on one Mac, floods of junk and silent connections, 20 million damaged messages, and ten minutes of pictures, video and sound with steady memory use. Not yet tested by hand in this version: a real iPhone with a real screen, locking and unlocking, sleep, and leaving out excluded apps.
- Also not yet tried by hand in this version: real macOS dialogs and password fields, the pairing panel, and the card that names the files to delete.
- Known limits of the iPhone link: the Mac does not show when a phone is only watching. This Mac's key for the link and the list of phones are files in `~/Library/Application Support/Oxidive/phones` that only your user can read, not in the Keychain; another program that runs as you could read them. While the link is on, a device on the same network can tell that Oxidive answers on its port. A paired phone can change System Settings where macOS asks for no password.

## 0.12.29, 2026-12-23

- "Done" needs proof when a task orders, pays, sends or deletes. After such a button is pressed, Oxidive checks that the window answered: its texts, its title, its windows or, when the page cannot be read, its picture. It waits up to 6 seconds. If nothing changed it says "I pressed … but did not see the page change. Please check it", and neither it nor a stronger model that takes over presses the button again. When it could press a button only by its place, it says so.
- A button that cannot be read asks first when the task is an order or a payment, or when the model sees on the picture that the click would order, pay, send or delete. As before, "never ask" in Settings turns this question off.
- The card for a payment says how much and what pays, read from the page on this Mac, and says so when the page is not clear. If the amount or the method changes while the card waits, a new card asks again.
- Files are moved, copied, renamed and put in new folders directly, without clicking through Finder, and Undo puts them back. Nothing is overwritten and nothing is deleted.
- A task that would change more than 20 files shows a card first, with the number, the folders and some of the names. This card shows even with "never ask" on, and in hands free.
- "Undo" / "hoàn tác" right after work on files puts the files back. More than two minutes later Oxidive asks which undo you mean, instead of pressing Command+Z in the app in front.
- Undo after typing takes out only the words the last task typed. The app's own Undo could take the text before them too. If you have changed those words since, nothing is touched and Oxidive says so. An empty line that Return made before the typing stays.
- A path typed in Finder no longer leaves an Undo. Pressing it could have reversed your own last move or deletion there.
- A row that its list has scrolled out of view is scrolled into view before the click.
- A new name in a save panel replaces the old one, and Oxidive reads it back before saving.
- A broken reply from Claude Code or Codex is asked again, no longer reported as finished.
- "Gõ số 1 trong TextEdit" / "type hello in Notes" types only the words, not the place.
- With two copies of a browser open, Oxidive looks at the windows of the one in front.
- Known limits: a page that changes by itself just after the press, such as a rotating advertisement, can pass for an answer. Undo of file work is kept only until the next task or until Oxidive quits.

## 0.12.28, 2026-12-23

- A smaller bar. It is as wide as what it has to say: a short one to ask or to follow a task, the wide one when you type, answer or open it. After six seconds without use, or once you had time to read the answer, it folds to its mark; a click, the bar's key or your voice opens it. Folding never takes the keyboard from the app you are using. It starts to fold only after your first request. "Keep the bar small when it isn't needed" in Settings turns that off.
- One thing at a time. A question stands alone with "Go" and "Cancel", and after a task only its answer stays. The bar's key, the "Ask something else" button or your voice bring the bar back.
- Less on the screen while it works: the glow around the screen shows only when Oxidive waits for you, large areas get no outline, and captions say "scroll area" instead of the system's own names.
- See the exact model behind Claude Code and Codex. The model list in Settings > Planner now comes from Claude Code itself and names versions ("Claude Sonnet 5.6" instead of "Sonnet (latest)"), and a line under the field says what your choice runs now, with its full id. For Codex, the default is the one your own Codex settings use.
- The mark on the result names, under the pointer, the model that planned the task, as the CLI reported it, and the Flight Recorder shows its full id. When a stronger model took over, both are shown.
- Tasks planned with Codex no longer leave screenshots on the disk. Earlier versions kept up to four per task in `~/Library/Application Support/Oxidive/cli-work`; those files are not removed for you, and you can delete them.

## 0.12.27, 2026-12-23

- Hands free hears more and starts less by itself. The Mac's own sound recognition tells speech from noise, the level follows the room, and quiet speech, a loud fan or music no longer decide whether you are heard. A voice as quiet as a television stays on this Mac until its words ask for something, and shows nothing. With synthetic voices on a pretend desktop, very quiet requests were heard right or nearly right 18 times of 21 (before: none), requests over louder music stayed in one piece 21 times of 21 (before: 2), a turn in noise closed 0.9 seconds after the last word (before: 10), and five minutes of television news started 1 turn in Vietnamese and none in English (before: 62 and 54). A pause of 1.2 seconds or more in the middle of a request can still split it, and a very quiet voice is sometimes misheard.
- Talk between people near the microphone is left alone: when the words are not for Oxidive, hands free does nothing and shows nothing.
- Hands free keeps listening after the microphone fails. One failed restart (a headset going away, the Mac waking up) used to leave it silent for good while the setting still said on. Now it keeps trying, tries at once when a device comes back or the Mac wakes, and the menu and Settings say when it hears nothing.
- A planner that cannot work says why. When Codex or Claude Code is signed out, or a plan, quota or spending cap is used up, the task ends at once and tells you what to do, instead of reconnecting for minutes. With no connection it says so within seconds. A network that hangs no longer leaves hands free deaf.
- "Stop" / "dừng" said while Oxidive is speaking hushes it, also when its own words reach the microphone.
- Command+comma opens Settings from the bar.
- The menu bar icon always shows. macOS can save it as hidden, which left no way to the menu; the update repairs that by itself.
- A held talk key alone decides when you have finished: a pause in the middle no longer ends the request.
- Voice mode has keys and a menu: double-tap Right Option for hands free and back, Option+Shift+Space for voice off and on. A short notice shows the mode. Both keys can be turned off in Settings.
- Game mode listens. "Turn on Game mode" / "bật game mode" and "turn off Game mode" / "tắt game mode" switch the same setting as the menu and Settings, at once and without the planner. "Turn on game" / "bật game" and common mishearings count too; with a game's name it stays an ordinary request. "Play this" / "chơi trò này đi" starts on the game in front, also after switching games: with a Gemini key one look at the picture tells a runner, a flying game or a platform level apart and its player starts at once; the planner chooses only when the look is not sure. "Again" / "ván nữa" starts another round, also right after "stop". "Stop" works at once while Oxidive is still looking for the player. Turning it off, "stop" or your own hand lets go of every key. On a Mac with synthetic voices, "play this game" / "chơi trò này đi" started and played the game in front 6 times of 6 across three games, 2.4 to 4.5 seconds after the words. "Bật/tắt chế độ game" was understood 20 times of 20, the English words "game mode" only 11 of 20: in Vietnamese say "chế độ game".
- macOS dialogs are yours to answer. Before every key, click and scroll Oxidive checks which window would get it: a system dialog gets none, and a game's keys stay in the game's window. When Settings says never to ask, the only thing Oxidive may still do in such a dialog is press Allow when the task needs it, and never in one about its own permissions; before, a key meant for the app behind could land in it.
- A key that would press a button that sends, pays or deletes asks first, as a click on it does: Return, Space or typed text that ends a form. Hands free also asks before Return sends a chat message.
- A question that appears while you type in another app no longer takes the keyboard, so your next Return cannot approve it by mistake. Return counts as "Go" only when pressed anew at least a second after the question is up, and a click on "Go" only after 0.4 seconds; before, a Return meant for another app could confirm a send, a payment or a deletion. Esc and "Cancel" work at once, wherever the keyboard is. The bar's shortcut brings the keyboard to the question. When Oxidive needs words from you, its box still gets the keyboard, but a sentence you were typing elsewhere is not sent as the answer.
- One-word commands such as "undo" / "hoàn tác" and "next tab" run at once, without the planner. With synthetic voices on a pretend desktop, "undo" worked 19 times of 20, clean and quiet alike; "hoàn tác" 16 of 20 clean and 12 of 20 quiet, as it is often heard as "hoàn tất". For that Oxidive now asks "Bạn muốn hoàn tác?" above the bar and undoes only on a click or, with the talk key held, "ừ" / "yes". Longer forms work best: "quay lại bước trước" 20 of 20 clean and quiet, "hoàn tác bước vừa rồi" 20 and 19 of 20. "Tab tiếp" said quietly is still not recognized. None of 80 other sentences set one off.
- Page commands understand more English ("scroll back up", "scroll all the way down", "a bit more", "show me the pricing section") and sentences that mix two languages ("scroll xuống một chút"). A short sentence that is no command in your language is heard once more in English on this Mac. With Vietnamese set and synthetic voices, English page commands handled at once went from 21 to 41 of 60, slide commands from 8 to 13 of 14. Mixed sentences improved less, on a page from 22 to 26 of 88, and three of those searched for a misheard word; the rest goes to the planner as before.
- A paused task goes on when you say "continue", "keep going", "tiếp tục" or "làm tiếp đi", not only "resume". On a card that asks for your approval these words approve nothing.
- When macOS keeps the key you chose for the bar, such as Control+Space, Oxidive says so, keeps the earlier key working and shows where to change it.
- The bar: a ring that turns while it works, a wave that follows your voice, and a glow that is no longer cut off. With Reduce Motion they stand still.
- Listening uses less processor time. On one Mac, measured twice each against 0.12.26: the app used 4 % of a core while hands free listened to a quiet room (before: 16 %), 6 % while someone spoke (before: 19 %), and 3 % as the corner pill during a task (before: 9 %).
- Games are watched in their own window. The players used to look at the whole screen when two copies of a browser were open, so a clock or a blinking caret passed for the game: a rhythm game then scored nothing, and now hit 146 of 146 notes in 3 rounds of 3. A runner that grows right after its start, as the browser's dinosaur does, is found again: 4 rounds of 4 were still running after 30 seconds, where most ended in the first second.
- In a browser opened a moment ago, Return waits until the page says what it would press, and asks if that button pays, sends or deletes. If the browser never says, Oxidive asks before pressing Return.
- "Press Enter once" / "bấm phím Enter một lần" presses the key, and "press Send" is no longer taken for the name of a key.
- Known limits: hands free was measured with synthetic voices and simulated microphone, sleep and network faults, not yet with many real voices or headsets.

## 0.12.26, 2026-12-22

- See what Oxidive heard. The sentence stays above the bar while the task runs and on its result. Click it to correct it: the task starts again with your words. The Flight Recorder keeps the sentence, which recognizer wrote it down, how loud the sound was, and a button to copy it.
- Nothing heard, nothing done. When no words were recognized, Oxidive says "Didn't catch that" and leaves the screen alone. Before, silence or a cut-off request could start a task that nobody asked for. In 60 tests with silence, hum and noise it did nothing each time; 72 of 72 recorded requests in Vietnamese and English were heard.
- Hands-free requests always ask before they send, delete, pay or allow something, also when Settings says never to ask, because an open microphone hears everyone in the room. Click Go to allow one; a spoken "go" does not count. Requests you type, or hold the talk key for, work as before.
- A new command bar: it moves with your voice while you speak, has a microphone button, shrinks to a corner pill while it works, and opens on a click. The question card shows what you asked for, and its buttons stay readable when another app is in front.
- Keys: Command+D in the bar starts talking and sends, Esc drops it. Esc twice within a second stops a task. Return in the empty box continues a paused one. Control+Space can open the bar (Settings), after you turn off the macOS shortcut that uses it to switch the input language.
- Scrolling by voice works when a window, such as Oxidive's own bar, lies over the middle of the page. A scroll that did not move the page is tried once more, and "already at the end" is said only when the page really is there.
- Fixed a fault in microphone capture that put a wrong sample into the sound 20 times a second.
- Control log for training a small on-device model, off by default and without a switch in Settings; it replaces the candidate logging of 0.12.25. When turned on, it writes the task's text and the names of the controls on screen to a file on this Mac. Nothing is sent anywhere.
- Known limits: a misheard word can still start the wrong task, so look at the sentence above the bar. Someone else's words can start a task while the microphone is open. A request of one word is sometimes heard and still not acted on: "undo" worked 18 times of 20 and "hoàn tác" 15 of 20 on a pretend desktop; the other times nothing was done. English voice navigation is measured for "scroll down" and the phrases listed under 0.12.24, not beyond them.

## 0.12.25, 2026-12-22

- Optional, off by default: Oxidive can keep, in its local run record only, the controls it saw at each click by name and the one it chose, to help train a small on-device model. Nothing is sent anywhere. Turn it on with the hidden setting logCandidates (or OXIDIVE_LOG_CANDIDATES=1).

## 0.12.24, 2026-12-22

- Move around a page by voice or typing, in English or Vietnamese, without the planner. "Scroll down" / "cuộn xuống" moves one screen, "a little" / "một chút" about a third, "more" / "nữa" repeats. "Start scrolling" / "cuộn liên tục" keeps going until "stop" / "dừng"; "faster", "slower" and "scroll up" steer it, and your own key, click or wheel ends it.
- "Jump to the ... section" / "nhảy đến phần ...", "go to the top" / "lên đầu trang", "go to the bottom", and "find ..." / "tìm chữ ..." with "next match" / "kết quả tiếp theo". What is not on the page goes to the planner as before.
- In a playing Keynote slideshow: next and previous slide, "go to slide 12", first and last slide.
- With hands-free on, the page reacts to "stop" while you speak, and keeps scrolling when you are talking to your audience rather than to it.
- Voice through Gemini: words of earlier turns no longer come back in later ones, and the language set in Settings is now passed on as a hint, together with English.
- Checked on a Mac in Chrome with synthetic speech: 100 of 100 Vietnamese and 20 of 20 English commands did the right thing once. Also checked with typed commands in Safari and Keynote. 10 of 10 existing scenarios around scrolling, short commands and ordinary tasks still pass.

## 0.12.23, 2026-12-22

- Clicks on boards and lists that change as you play are more accurate: when the planner names one square or item but points at the numbered row of another (the numbers shift after each move), Oxidive goes by the name. In a board game test, 3 of 13 clicks landed on the wrong square before; after the fix, 20 of 20 landed right.
- Full test of this build: 30 of 35 ordinary scenarios on the first pass, and 4 of the 5 that failed passed 2 of 2 on a rerun (two had been blocked by a system dialog). No ordinary task turned Game mode on. Game mode turned on by itself for the dinosaur runner (300 seconds, about 300 obstacles) and a platform level (84 seconds), and stayed off for 2048 (reached 256) and chess.

## 0.12.22, 2026-12-22

- Game mode is now a choice in Settings: Auto (the default: on for a task that plays a real-time game, off otherwise), Always on, or Off. Every install starts on Auto.

## 0.12.21, 2026-12-22

- Game mode turns on by itself when a task asks to play a real-time game that is on the screen (a platform runner, an endless runner, a flying or rhythm game), for that task only; the saved setting is not changed. The check looks at the request and the first screen in about 0.7 s, and only runs when the request has a word like play, game or chơi. On 45 test screens it was right every time: action games turned it on, while board games, 2048, puzzles and ordinary tasks did not. OXIDIVE_AUTO_GAME=0 turns it off.
- With Gemini as the planner for harder tasks, a reasoning setting of none no longer makes every request fail: it is sent as low, the lowest Gemini accepts. Refused planner requests now show the server's reason.

## 0.12.20, 2026-12-22

- Game mode plays a game embedded in a web page within the game itself, not the whole browser window: the page's header, footer and bars are no longer read as part of the level.
- Platform runners: until the game's speed and jump are measured, Oxidive uses the usual values for the genre, so the first obstacle of a level, which comes before anything can be measured, is jumped too. A death in the first moments of a try is not counted as a game. On a platform level in the browser, tries went from about 1 second to 48 to 59 seconds each.

## 0.12.19, 2026-12-22

- Background web window: links and buttons that would open a new tab or window (links set to open in a new tab, pop-ups, cmd- or middle-clicks) now open inside the background window, so Chrome no longer jumps to the front and your typing stays in your own app. Checked on a Mac with a page of such links: right answers, and the app in front stayed in front in every sample.
- Replies come in the language the task is written in: an English task gets an English answer even when the voice language is Vietnamese; the voice language is used when the task's language is unclear.
- Answers are plain text: no more stray ** or # marks in the bar.

## 0.12.18, 2026-12-22

- Chrome link: a task no longer stops for up to a minute while Chrome asks to allow the link. The question is waited on in the background for up to an hour, the task goes on without the page tools meanwhile, and the link is made whenever Allow is answered, even late. Chrome shows one question at a time instead of one per task. Checked on a Mac: after one Allow, three web tasks in three separate runs went in the background window with no further question, and the app in front stayed in front the whole time.

## 0.12.17, 2026-12-22

- Chrome link: once Chrome allows the link, Oxidive keeps it for as long as Chrome runs, so Chrome asks once per Chrome session instead of again after a couple of hours unused. The Settings note now says so.
- Background web tasks start only on a link Chrome has already allowed. Before that, the task runs in the front window, where Chrome's question can be seen and answered, instead of waiting on it unseen and then jumping to the front.
- Chrome's question about allowing the link is never dismissed by the model. Its Allow button follows the permission rule: you are asked, or with bypass on it is allowed and written to the run log.
- Searches use the language the task is written in: an English task searches in English even when replies are set to another language.

## 0.12.16, 2026-12-22

- New setting, off by default: run web tasks in a background Chrome window (Settings, under Chrome link, which must be on). A task that names a web address or asks for a web search runs in a Chrome window of its own behind your work, driven through the page itself, so the mouse, the keyboard and the app you are using stay yours. Your Chrome's sign-ins are used; your tabs are not touched. Tasks that involve another app, a file, the clipboard or a page you already have open run as before, and so does any task when the window cannot be opened. In a test of 15 web tasks run 3 times each, the background window finished 41 of 45 with a median of 4.9 s and kept the app in front every time, against 34 of 45 at 6.1 s in the front window. Long sign-up forms and heavy pages are still slow.
- Full regression with Gemini, setting off: 29 of 35 on the first pass; the failed scenarios passed on a rerun apart from the known flaky screenshot and Shortcuts ones (two failures were dropped connections to the model).

## 0.12.15, 2026-12-22

- A click aimed at a spot with no named control is no longer sent when another app's window or a notification banner sits on top at that point. The click would have landed in the wrong app; instead the planner is told what covers the spot and can move it, bring the right app forward or look again. The Dock and full-screen overlays are not counted as covers. The check takes under a millisecond. In a full regression with it on and off it refused no click wrongly (31 of 35 against 30 of 35, the rest the known flaky scenarios). OXIDIVE_POINT_CHECK=0 turns it off.

## 0.12.14, 2026-12-21

- Oxidive now works out at the start what kind of task it has, from the request and the first screen, in the background. Tasks that need thinking several moves ahead, such as board games and puzzles, get more reasoning for that task only; the saved setting is not changed and ordinary tasks stay fast. On a test set of 37 screens this check was right 97 to 100 percent of the time. Without a Gemini key, the planner answers the same check. OXIDIVE_TASK_KIND=0 turns it off, and OXIDIVE_LOOKAHEAD_EFFORT sets the raised effort (default high, 0 for none).
- The fast arrow-key lane starts only on sliding tile games played with the arrow keys. It no longer takes over other grids such as boards, spreadsheets, calendars and number puzzles.
- Text fields the planner names in its own words ("move box", "search field") are found and filled. Typing on a page where nothing has focus goes into the page's only field.
- System permission prompts: without bypass, Oxidive asks you on a card and never answers one by itself. With bypass on, it answers them and writes each one to the run log.
- Full regression with Gemini: 32 of 35 (the typing scenario passed 2 of 2 on a rerun once test windows left open by another test were closed; the others are the known flaky ones).

## 0.12.13, 2026-12-21

- Game mode plays side-scrolling platform games where the character runs by itself and one key jumps: it maps the path ahead from the screen, tells blocks to land on from spikes and pits, and measures the game's speed and jump. The model picks it for such levels and keeps the endless-runner reflex for flat runners. On one well-known platform level it reached 56 to 85 percent of the level, where the runner reflex reached 5 percent.
- The endless-runner reflex recovers in games that restart by themselves, finds the player by its colour on busy backgrounds, handles obstacles that come in clusters, and no longer takes a background that fades (day to night) for game over.
- A click on a large area such as a game's canvas is no longer refused because something is drawn on top of it.
- Behind a switch, off by default: voice commands for Oxidive itself (hide, show, be quiet, speak again, repeat), in English and Vietnamese.
- Limits: the game's window must be in front with keyboard focus and the level running; levels with unusual art, moving platforms or gravity changes may not be read well.
- Full regression with Gemini: 32 of 35 (the reading scenario passed 2 of 2 on a rerun; the others are the known flaky ones).

## 0.12.12, 2026-12-21

- Ask about what the mouse is on: point at something and ask "What does this do?" or "Cái này để làm gì?". Oxidive marks the control under the pointer and answers about that control, without clicking it. Checked in System Settings, Finder and Chrome, in English and Vietnamese: 6 of 6 answers were about the item under the pointer, against 0 of 6 before (it described the whole app or clicked around). It applies only to short requests that say "this", "that", "here", "cái này", "nút này", "đây" and the like; OXIDIVE_POINTER_ASK=0 turns it off.

## 0.12.11, 2026-12-20

- Faster key-driven work on screens laid out as a grid: the task can start straight in the fast keyboard lane (the model hands the task to the planner when it is not done with keys), a slow reply is asked again after 1.2 s instead of 2 s, and each reply carries up to 3 keys chosen from the board (OXIDIVE_LEAN_KEYS sets 1 to 6). In tests, 3 keys a reply finished more often than 6.
- Checked that ordinary tasks on grid-like screens are not taken by the fast lane: a Finder list, a Calendar month and a Numbers sheet were all done by the planner, correctly.
- Full regression with Terra: 31 of 35 (the known flaky clipboard, screenshot and Shortcuts scenarios, and one dropped connection that passed 2 of 2 on a rerun).

## 0.12.10, 2026-12-19

- Faster replies with OpenAI planners: when no reasoning effort is chosen, the model thinks only when it helps, with no thinking on ordinary steps and a little after an action fails. Full regression with Terra, 3 runs each: 92 of 105 passed in 438 s a run on average, against 91 of 105 in 556 s before.
- Faster key-driven work on screens laid out as a grid: several keys go in one reply and are pressed as they arrive, with the grid read as text.
- More reliable start: a task started from a link or the bar no longer types into Oxidive's own bar, the app it is for comes back in front at once, and a link that launches Oxidive no longer crashes it.
- Full regression of this build with Terra: 32 of 35 in 423 s.

## 0.12.9, 2026-12-19

Faster, from an independent review of 0.12.7 and further experiments. Full regression with Terra, new against old behaviour on the same build: 29 of 35 against 28 of 35, and 442 s against 577 s in all (23% less); for example Calculator 6.7 s against 15.5 s, a new folder and save 53 s against 102 s.
- Which app is in front is asked through Accessibility (about 0.1 ms) instead of running lsappinfo twice (about 10 ms), which happened some 13 times per click.
- Opening an app or a link watches the whole screen again while it settles: since 0.12.6 it watched only the old front app's windows, and 78% of opens waited the full 1.5 s.
- Controls are read with one Accessibility call each instead of seven (Chrome 76 ms to 34 ms, Claude 145 ms to 54 ms, the same controls).
- Before a click by name, the control under the point is checked: another control or a sheet on top refuses the click (it stopped a wrong "New Folder" click; no false refusals in 12 runs).
- A click by row number is checked under its point first; if the page moved, the control is found again by name.
- Control names are limited by characters, not bytes: long Vietnamese labels were left out of the list.
- Behind switches, off: reading only visible rows (OXIDIVE_AX_MULTI=visible), a stricter done check (OXIDIVE_STRICT_DONE=1), a hot-corner guard (OXIDIVE_CORNER_GUARD=1).

## 0.12.8, 2026-12-19

- Text of a few words goes straight into a native app's text field through Accessibility, instead of key by key (web pages still get real keys, and the field is read back after). Measured on the typing scenarios with Terra, 2 runs each: 8 of 8 passed either way; typing in TextEdit 14 s to 9 s, a save dialog 65 s to 35 s, a new folder plus save 78 s to 49 s. OXIDIVE_AX_TYPE=0 turns it off.

## 0.12.7, 2026-12-19

- A click on a button whose Vietnamese label sends, pays or deletes ("Gửi", "Thanh toán", "Xoá vĩnh viễn", "Đặt hàng") is held for a check like its English twin: 8 of 8 caught, 0 of 8 before.
- "Open <app>" brings forward an app that is already running even when it is not in Applications (found through Accessibility).
- Behind switches, off by default until they are checked live: an instant click for a request that is only "click <name>" when exactly one control has that name (OXIDIVE_INSTANT_CLICK=1), pausing when the user moves the mouse before Oxidive has used the pointer (OXIDIVE_HANDBACK=1), and a window-list check before the first action of a reply (OXIDIVE_FENCE=1; it made the folder-and-save scenario slower, 70–80 s against 41–57 s).

## 0.12.6, 2026-12-19

Three ideas measured on this Mac with Gemini Live before they went in:
- After an action, Oxidive waits only for the app in front (and the menu bar) to settle; another app animating elsewhere no longer holds the wait to its cap. Live regression: 1.07 s to 0.78 s of waiting per action, 13.1 s to 10.3 s a scenario.
- The controls on screen go to the model as a numbered list ("[12] Save"), and a click can name a row by its number instead of a guessed point. Gemini Live picked the right control 86% of the time instead of 77%, and answered first in 565 ms instead of 800 ms. Controls with the same name keep each their own row.
- When a window, sheet or dialog opens or closes between two actions of one reply, the rest of the reply does not run. It stopped 5 of 5 typings into the wrong document in the test.

Key-played games on a grid of text (2048 in a web page):
- The board is read as text from Accessibility each turn (every board right in 635 checks), moves settle on the board itself, and turns that only press keys skip the screenshot and use a short streamed request (about 0.7 s of model time instead of 1.0 s), 3 moves a reply, with a careful low-effort turn when the board is nearly full. On the seeded 2048 test page with gpt-6.1-terra: 256 reached in 3 to 4 games of 10 at 67 to 141 s, where 0.12.5 reached it in 0 of 3.

Regression with Terra: 32 of 35 with everything on (the middle-click scenario passed 3 of 3 on a rerun; clipboard read and Shortcuts feed failed as before).

## 0.12.5, 2026-12-19

- OpenAI planners talk to OpenAI over one open connection (the Responses API on a WebSocket, fast tier), sending only what is new each turn. With gpt-6.1-terra a turn takes about 1.05 s instead of 1.6 s. Chat Completions stays for other servers, and OpenAI's newer models get max_completion_tokens instead of max_tokens, which they refused.
- Settings > Planner has a Reasoning effort choice (None to High) for planners other than Gemini.
- Key-played games such as 2048: arrow keys never count as "going round in a loop" (it ended two of three games); a move that changed nothing is reported and not sent again until the board moves; the model is asked for one move chosen from the board each reply; a "done" before the number the task asks for ("Reach 256") shows on screen goes back, so it no longer claims 256 at a 64 tile; Oxidive never restarts a game on its own. Measured on a seeded 2048 page with Terra: 0 wasted keys a game (was a quarter to a third).
- A click described as an area ("2048 game board") is no longer pulled to a browser tab whose name is part of the label.
- Only the newest screenshot is sent to Chat Completions planners, and their history is shorter.
- Regression with Terra over the new connection: 33 of 35 (clipboard read and Shortcuts feed failed).

## 0.12.4, 2026-12-19

- A task started from the bar or a link no longer leaves Oxidive itself in front. Keys and background presses went to Oxidive instead of the page, so a search box stayed empty.
- A click meant for "Search the docs" no longer lands on the "Docs" heading above the box: a control whose whole name is the label wins over a part of it under the aim.
- A "done" right after a Return that changed nothing on screen goes back once, so a page that searches only with its button is not reported searched.
- Checked through the app in background mode, on realistic pages: Docs search 5 of 5 right in about 5 s (before: 2 of 3 took 38 to 50 s), Todos "add milk and mark it done" 3 of 3 in 7 to 10 s.

## 0.12.3, 2026-12-19

- Typing into a field on a web page works in the background mode again. Chrome took the Accessibility click on a search box but kept the focus elsewhere, so the text went nowhere or into the address bar, and Oxidive still reported the search done. Text fields in web pages now get the real pointer and keys. Checked through the app: 9 of 10 bench runs ended with the right page state (Todos 5 of 5, Docs search 4 of 5, the fifth still running at 45 s), against 0 of 10 before.
- After typing, Oxidive reads the field back. If the text is not there, or it landed in the browser's address bar (put back with Escape), the model is told, and a "done" after it goes back once.
- A click on a text field that leaves the focus elsewhere moves the focus into the field.

## 0.12.2, 2026-12-18

- Settings > Voice > Speech to text is now a list of speech models, like OxiMux's: Gemini Live (cloud, fastest), the Mac's own recognizer, and seven models that run on this Mac and download when picked, each with its size and what it is good at, and a Recommended mark for your language: Zipformer Vietnamese (57 MB, 10.2% of words wrong on real Vietnamese speech, fast), Whisper Turbo, Whisper Large v3, Whisper Small, Parakeet v2 (English), Parakeet v3 (25 European languages) and SenseVoice (Chinese, English, Japanese, Korean, Cantonese). A model on this Mac keeps your voice here and needs no key; it can be removed again. The on-device helper now runs Zipformer, Whisper, Parakeet and SenseVoice. Checked: a Vietnamese sentence through Zipformer came back word for word.
- A "done" that names something in quotes ("milk") which nothing on screen shows goes back to the model once, to check the step really worked.

## 0.12.1, 2026-12-18

- Opens what you named as soon as you pause: "Open Calculator … (a pause) … and compute 12 times 7" opens Calculator during the pause. Measured, 3 runs each: first action at 1.6 s from your first word instead of 4.6 to 5.2 s, 2.1 s before you finish speaking; the answer was right every time. Only opening an app or a page starts this way, so more words afterwards change nothing.
- Secrets stay on the Mac: API keys (by their prefixes), tokens, JWTs, private keys and card numbers (13 to 19 digits that pass the Luhn check) in anything read from the screen, a document or the clipboard are replaced with a placeholder before text goes to the planner, with every planner. Password managers (1Password, Bitwarden, Passwords, Keychain Access, Dashlane, KeePassXC) are painted out of screenshots and Oxidive never acts in them.
- In background mode, drawing and dragging wait while you move the mouse, and go on 1.5 s after you stop, instead of taking the pointer from you.
- Opening an address that a Chrome tab already shows goes to that tab instead of opening a copy (asked twice for the same page: one new tab, not two).

## 0.12.0, 2026-12-18

- Chrome link (beta, off by default; Settings > Automation): with Chrome in front, Oxidive reads the tools a web page declares through WebMCP and calls them directly (`web_tool`), and clicks and fills page elements by name through the page (`web_click`, `web_fill`), with no aiming. Turn on remote debugging once at chrome://inspect/#remote-debugging. Chrome asks to allow each new DevTools connection, so one resident link holder keeps the only connection and every task shares it: Chrome asks once (30 separate processes made 1 connection in a test). Cloud bench, whole loop with a stand-in planner and headless Chromium 158: 25 task/path pairs x 3 runs, 75 of 75 passed; the link adds about 12 ms to each look in Chrome. Not yet measured with a real planner on a Mac (`scripts/web_ab.sh`).
- Measured on this Mac with the real planner, 15 web tasks × 3 runs each: with the Chrome link 41 of 45 passed against 26 of 45 without it, and the median task took 6.5 s against 16.9 s (62% less). Chrome 159 asks once to allow the connection; Oxidive keeps that one connection for later tasks.

## 0.11.3, 2026-12-18

- Starts while you are still talking. Gemini sends its transcript only after the talk key comes up, so the Mac's own speech recognizer now listens alongside it (on this Mac, nothing sent). A finished part of a spoken task that is a plain, safe command ("open Calculator, then...", "click Wi-Fi and...") runs at once. Measured on "Open Calculator, then compute 12 times 7", 3 runs each: first word to first action 2.6 s instead of 4.2 s, and the first action starts 0.55 s before you finish speaking (it came 0.8 to 1.2 s after). The answer was right every time.
- Corrections win: "Click Wi-Fi. No, wait, click Bluetooth instead" clicked Wi-Fi 0 of 3 times and opened Bluetooth 3 of 3. Sending, paying, deleting, closing and typing never start early.
- Settings > Voice: "Start while I'm still talking" (on). It needs speech recognition that runs on the Mac for your language: English does; Vietnamese on macOS 15 does not, so it stays off there.

## 0.11.2, 2026-12-18

Drawing, after a side-by-side with another agent's drawing demos (Excalidraw, jspaint, Freeform):
- Strokes land where they are meant to. The stroke tool took positions in percent of the canvas while the model gave screen positions, so every stroke collapsed to one spot and jspaint stayed blank. Strokes now use the screen grid like every other tool, can follow a freehand path through many points (swirls, circles, letters), and are kept on the page's canvas when they start off it.
- Excalidraw: a one-letter shortcut (r for rectangle) typed into the address bar when it still had the focus; the page now gets the focus first. Clicks on its drawing area are no longer refused. Shapes are drawn live, one by one, with their labels and colours: the diagram from the comparison took about 110 s, against 217 to 272 s before, when the model gave up and pasted generated JSON through DevTools.
- Freeform: typed text never reached a new text box (it was set through Accessibility on the board, which reports success and shows nothing). Text now goes in as keystrokes: the clock's numbers appear.
- The model now uses the app or site the task names, even when another drawing app is on screen, and is told that a picture is done only when every part shows.

Staying out of loops and out of your way:
- A loop of a few actions that changes nothing (6 of the last 12) ends the task with a question instead of running on; 4 gives the model a warning first. Games that repeat keys and move the screen are not affected.
- Ten actions that did not run in one task end it, instead of correcting in circles.
- While you type on the real keyboard, Oxidive waits, and goes on 2 s after you stop (key presses after Oxidive's own last input are taken as yours).
- Run logs record, for every action, the time from the planner's command to the input going out (about 0.15 s for a click).

## 0.11.1, 2026-12-18

- Drawing apps on the web (Excalidraw and the like): a click aimed inside the drawing area went to the area's hidden caption elsewhere on the page ("Drawing canvas", at the top), so text meant for a shape landed outside it. When a label matches only a plain caption far away while the aim is on a large area, the click now stays where it was aimed. On excalidraw.com, Oxidive draws a rectangle, a circle and an arrow between them in about 20 s.

## 0.11.0, 2026-12-18

- Game mode, three new local reflexes that play at the screen's speed (about 20 ms a look) with no model in the loop. They assume nothing about a game's numbers: each finds the player, measures speed, key lag and jump or lift from what it sees, and plays until game over.
  - `runner`, for side-scrolling jump games such as Chrome Dino: tracks every obstacle with its own speed, jumps on time to contact, holds the key for a full jump, can fall fast, and keeps going through the night colours. On the real Chrome Dino on a Mac it ran 5 minutes without dying, twice (417 s without fast fall, 300 s with it).
  - `flyer`, for fly-through-the-gap games such as Flappy Bird, also over busy, scrolling backgrounds: on the open-source Floppy Bird it passed 28, 27 and 106 pipes in three games on a Mac, and 366 pipes without dying in a longer run on Linux. Given a whole window or screen, it finds the game's own rectangle around the player first, so the rest of the screen does not confuse it.
  - `tapper`, for games where notes fall onto targets: 146 of 146 notes within 50 ms on the test game.
- Limits: the page must have keyboard focus; the flyer's player must have colours the background lacks; the tapper needs targets that light up on a press and has no held notes. Through Game mode on a Mac: Chrome Dino reached 9,557 points and was still alive after 8 minutes; the kite test game passed 13 gates in 30 s; the falling-notes test game, 55 presses in 20 s.

## 0.10.5, 2026-12-18

- AirPods microphone, rebuilt: the microphone is now captured with an Audio Queue that asks for 16 kHz mono, instead of AVAudioEngine. AirPods change their rate the moment their microphone opens (48 to 24 or 16 kHz); the engine then stopped itself or refused its tap ("Input HW format and tap format not matching", -10868). The queue converts from whatever the device gives, so the change no longer matters: tested by changing the input's rate mid-sentence, and the sentence came through whole. Other Mac dictation apps made the same move for the same reason.
- If no sound arrives (a Bluetooth microphone can take 2 to 3 s to come up the first time), Oxidive restarts the microphone, and after two tries uses the Mac's own microphone for that request.

## 0.10.4, 2026-12-18

- AirPods microphone, third fix: "Input HW format and tap format not matching" at the start of listening. A Bluetooth input can change format between reading it and starting; Oxidive now retries at once with the input's own format, tries again half a second later, and if it still cannot start, listens with the Mac's own microphone for that request instead of showing an error.

## 0.10.3, 2026-12-18

- AirPods microphone, second fix: starting a Bluetooth microphone makes macOS report a configuration change right after, and 0.10.1 rebuilt the microphone on each one, which caused the next change: a loop that ended in error -10868. Now Oxidive waits for the changes to stop and does nothing if sound is still arriving. If the input really stopped, it starts it again in place; if it still will not hold, it uses the Mac's own microphone for that request. A start that fails while Bluetooth is switching is tried once more half a second later.

## 0.10.2, 2026-12-18

- The menu and Settings put what you use most first. Menu: Ask, Recent Tasks, Recipes; then Settings and Flight Recorder; then Set Up, Runs Folder, Diagnostics and Check for Updates just above Quit.
- Settings > General: Shortcuts, Interface language, Permissions, and Updates last. Planner: provider, key and model first, then multi-step tasks. Voice: mode, language, microphone, test and reply voice first; the speech-to-text engine in its own section below. Actions & Safety: speed, limits and your instructions first; in Safety, the ask-before choice first and the rarely changed switches last.

## 0.10.1, 2026-12-18

- AirPods and other Bluetooth microphones: when the microphone turns on, AirPods switch profile and their rate changes (44.1 to 48 kHz). Oxidive now taps the input in its real format and, after a change, waits for it to settle and opens the microphone again, instead of hearing nothing or failing with "Input HW format and tap format not matching".
- No more core restarts while the Mac sleeps: the watchdog took the sleep for a hang and restarted the core every 15 to 18 minutes all night. A wake from sleep now resets it.
- Second look at plain buttons (Gemini Decision 2, about 0.3 s, on by default when there is a Gemini key): before clicking OK, Continue, Confirm, Yes and the like, Oxidive asks whether the text around the button means it sends, pays, transfers or deletes; if so it asks you first, like any risky click. On 20 labelled clicks it judged all 20 right. Settings > Actions & Safety. Skipped when "never ask" is on.
- The "done" double-check stays off by default: on the 35-task regression it sent back 7 correct "done"s (a drag or a held key leaves nothing to see) and caught no wrong one.

## 0.10.0, 2026-12-18

- Settings > Voice: a clear Mode choice instead of two switches, each with a line on what it does: Push to talk (hold Right Option to speak, let go to send), Hands free (just speak, a short pause sends it; best in quiet places) and Off.

## 0.9.9, 2026-12-18

- Settings: the first tab no longer shows a blue focus ring all the time; only the selected tab is highlighted.

## 0.9.8, 2026-12-18

- Settings in tabs, like the Mac's own settings windows: General, Planner, Voice, Actions & Safety, Automation. No more one long page.
- Hands-free voice (beta, off by default): Settings > Voice > Hands-free. The microphone stays open; speaking starts a request and a pause ends it, with no key to hold. It does not listen while Oxidive itself is talking. The first moment of speech is kept so the first word is not cut.
- Games: in 2048, Oxidive plays about one move a second until the game is over. Chrome's dinosaur game needs reactions within tens of milliseconds: normal mode cannot keep up, and Game mode (local reflexes) jumps the first cacti but does not last long yet.

## 0.9.7, 2026-12-18

- Long sessions: a dropped or silent planner connection is reconnected with growing pauses for as long as the task makes progress (only eight failures in a row end it); the API planner's history keeps screenshots only in the last two turns and, past 30 turns, only the task and the last 20 turns; a task stopped for looping hands over to the stronger model; after the stuck-task watchdog restarts Oxidive, the task resumes once by itself from the screen as it is.
- Scheduled tasks: Settings > Scheduled tasks, one per line, "08:30 task" every day or "every 45m task" / "every 2h task". They run while Oxidive is open and the Mac is awake; one due while another runs waits for it.
- The Mac does not idle-sleep or dim while a task runs.
- A rare hang is fixed: raising an app's window went through AppleScript, which waits forever on an app with a menu or dialog open. It now gives up after 4 s, and windows are raised through Accessibility.
- Leaner looks: in the same window, only the controls that came and went are sent to the planner.
- TextEdit: the planner closes the Open window before making a new document (cmd+n with it showing makes none).
- fill_form clicks each field before typing.
- Full regression 30 of 33 (TextEdit, Save dialog and the multi-app task 9/9 in reruns).

## 0.9.6, 2026-12-18

- Multi-step tasks about 2.6 times faster: the stronger model writes a short plan once, then Gemini Live carries it out step by step; the stronger model still takes over if Live gets stuck. Six multi-step test tasks took 57 s in all instead of 148 s. The plan shows in the corner pill when you hover it.
- "Done" can carry a check Oxidive reads itself (where the result shows and what it should read): a match ends the task at once, a mismatch goes back with what the screen really says. A web form now takes about 6 s instead of 13 s.
- A made-up result is caught: a number in the answer that neither the task nor any text read on screen contains is sent back once.
- New tools: choose a menu item by its path ("View > Scientific") in one step; fill several form fields in one step; pick a file in an Open or Upload dialog by its path; draw a stroke inside a named area such as a canvas (canvas drawing 4/4, was 1/3).
- Chrome-based browsers and Electron apps are asked for their full accessibility tree, so web pages expose their links, fields and buttons.
- Actions can say what should show after them; the rest of a reply runs only if it did.
- The same action four times in a row brings a warning, and ten stops the task. A Settings scroll that looped for 160 s now takes 17 to 32 s.
- Finder: Shift-click range selection works (the planner switches to list view first).
- Safety nets: writes to the planner connection give up after 10 s; a task stuck on "thinking" for 90 s restarts the core and says so; slow phases are logged.
- Full regression: 31 of 33, run in 10 minutes (was about 40).

## 0.9.5, 2026-12-17

- Talk over a running task: holding the talk key pauses the task's actions at once; when you let go, what you said reaches the planner with a fresh look and the actions it planned before your words are skipped. Say "Thôi, đổi ý, chỉ mở Bluetooth" in the middle of a long task and it switches without finishing the old plan first. Typed words mid-task skip the old plan the same way.
- A task never works in Oxidive's own windows: with Settings in front, starting a task steps back to the app you were using.
- Guide mode opens the app or page it needs by itself, then shows you the clicks.
- The paused state reads "Paused" whether you paused it, held the talk key or took the mouse.

## 0.9.4, 2026-12-17

- Stop always stops: a short phrase that means stop, typed or spoken while a task runs, in English or Vietnamese ("stop", "Stop.", "dừng lại", "thôi đi", "ngừng", "huỷ"), ends the task at once. Before, it went to the model as a new instruction.
- Games played with keys (2048) run faster: several moves per look and a shorter wait after arrow keys, 0.8 to 1 s per move instead of 1.6 s. The planner keeps going until what you asked for happens (until the game is over) instead of stopping after a few moves.
- Vietnamese voice on this Mac: Settings > Speech to text > Vietnamese on this Mac, with a one-click model download (about 57 MB, sherpa-onnx zipformer). Spoken tasks are recognized on the Mac in a quarter of a second, with no key. Without a Gemini key, voice now falls back to it (Vietnamese) or to Apple's recognizer instead of asking for a key.
- Typing into a new window that is not focused yet (TextEdit after its Open panel) raises the window first. A middle click hovers the link a moment first, as browsers need.
- Full regression: 30 of 33 on the first pass; the two flaky ones then passed 4/4 each (drawing on an unnamed canvas stays weak).

## 0.9.3, 2026-12-17

- Cmd+V, Cmd+C, Cmd+X, Cmd+A and Cmd+Z work again in Oxidive's text fields (pasting an API key in Settings or in the setup window did nothing): a menu-bar app has no Edit menu of its own, so Oxidive now adds a hidden one.

## 0.9.2, 2026-12-17

Stable again: every change since 0.5.0 (recipes, Vietnamese interface, new tools, injection guard, Homebrew, Claude Code and Codex planners) with the fixes below. Full regression: 32 of 33 tasks on the first pass (0.5.0: 21 of 30); the one miss was a test that checked too early.

- Web forms: reading a result now also returns the short texts near the spot, so the line under a form after Send is found (web form 4/4, 9 to 20 s; before 2/3, 28 to 49 s).
- Read text beats the picture: the planner is told that what read_text returns is exact (Calculator's display 4/4).
- Typing into a window that is still opening waits for it to take the focus, and says so when the text went nowhere. TextEdit: cmd+n makes the new document (TextEdit and Save dialog 3/3).
- Multi-step tasks are quicker: the stronger Gemini model thinks less (a 4-pane Settings tour 30 s instead of 48 s), and is told when the pane it clicked is already open, instead of clicking it again.
- The screenshot tool is now save_screenshot and saves a file only when you ask for one (it was leaving files on the Desktop).
- MCP servers: add your own in Settings > MCP servers (the usual mcpServers JSON, local servers). Their tools are offered to the planner; one its server marks read-only runs straight away, any other asks you first, unless bypass is on.
- The corner pill shows the last steps when you hover it.

## 0.9.1 (beta), 2026-12-17

- Settings > Planner: the Model field has a list of the models the chosen provider offers. Codex lists its own models; Claude Code offers Sonnet, Opus, Fable and Haiku; Gemini and OpenAI-compatible APIs list theirs from /models. A model name can still be typed in.
- The stronger model for multi-step tasks is picked in two steps: Gemini, Claude Code or Codex, then its model.
- Claude Code and Codex answers that hold several steps in one reply are read in full.

## 0.9.0 (beta), 2026-12-17

- Plan with the subscription you already have: Claude Code (your Claude plan) or Codex (your ChatGPT plan), installed and signed in on this Mac. No API key for Oxidive. Pick it in Settings > Planner > Provider, or only for multi-step tasks under Stronger model; the setup window offers it instead of a Gemini key.
- How it runs: Oxidive starts the CLI in an empty folder of its own, with the CLI's own tools, your settings, hooks and MCP servers off (Codex: shell, apps and browser off, read-only sandbox, every approval declined). The CLI only plans; every click and keystroke still goes through Oxidive's checks. Oxidive never reads the CLI's login: it only asks `claude auth status` or `codex login status`. A Claude Code set to an API key is refused, so your plan is used, never API billing.
- Each step takes a few seconds, slower than Gemini Live. Measured on 8 regression tasks with no Gemini key: Codex 8/8, Claude Code 8/8 (after one fix).
- Your use is governed by Anthropic's and OpenAI's terms for those products.

## 0.8.0 (beta), 2026-12-17

- Prompt-injection guard, on by default: once text read on screen gives orders to an AI ("ignore previous instructions", "note to AI agents"), clicking Send, Delete, Pay or the like, and opening an address that is not in your request, ask you first, even in bypass mode.
- Skills: put notes for an app in ~/Library/Application Support/Oxidive/skills/<App name>.md (or <App name>/SKILL.md) and Oxidive reads them whenever that app is in front.
- Links: oxidive://run?task=...&mode=act|guide|dry_run puts a task in the bar from Raycast, Shortcuts or a script. It never runs by itself: press Return.
- Homebrew: brew tap nhtera/oxidive https://github.com/nhtera/oxidive, brew trust nhtera/oxidive, then brew install --cask oxidive.

## 0.7.0 (beta), 2026-12-17

- Vietnamese interface: Settings > Interface language (System, English, Tiếng Việt) covers the setup window, the bar, the menus, Settings and the notes.
- New tools for the planner: type into a field by its name in one step (forms take half the steps); read or write the clipboard (never while an excluded app is in front); save a screenshot of the screen or the front window to the Desktop or the clipboard; put an app's window in front, on the left or right half, full or centered; wait until a control or a text appears (a download, a page, a result), up to two minutes.

## 0.6.0 (beta), 2026-12-17

- Recipes: after a task goes well, the bookmark on its result card saves it under a name. Typing that name (or picking it in Menu > Recipes) repeats the steps without the model, finding every control again by name; if the screen is different, Gemini Live takes over from there. Rename or delete recipes in Finder (Menu > Recipes). Measured: a 4-page System Settings tour went from 12.5 s to 6.0 s; the Shortcuts demo rebuilt its shortcut in 25 s instead of 232 s.
- A task the fast planner gets stuck on (or gives up on) is handed to the stronger model, which continues from the screen as it is. With "Double-check done" on, the stronger model also checks the fast planner's result on hard tasks.
- Hard tasks still plan with the stronger model from the start: letting the fast one try first was measured slower on the hardest tasks.

## 0.5.0, 2026-12-17

The first Stable release: new versions now reach the Stable channel only after the live regression passes; Settings > Updates > Channel picks Beta for earlier builds.

New actions, on a par with other computer-use agents:
- Click with cmd, shift, option or ctrl held (select several files, a range), and middle-click (open a link in a new tab).
- Hover over a control without clicking (menus that open on hover, tooltips).
- Press and release the mouse separately, for drawing and free-form drags.
- Hold a key for a time in every mode (seek in a video, repeat a key), not only in Game mode.
- Zoom: look at one region at full resolution to read small text.
- Scroll sideways (wide tables, timelines).

Steadier:
- A "done" given before doing anything, on a task that asks for an action, is sent back once (it had once claimed a Finder selection it never made).
- A crop past the screen's edge no longer crashes the core (found by the new panic log).

Test net (0.4.1 work, in this release): update channels, CI on GitHub, a 30-scenario live regression with saved results, and the engine split into smaller modules.

## 0.4.0 (beta), 2026-12-17

Stability: when something goes wrong, Oxidive recovers or leaves a trace.
- Logs in ~/Library/Logs/Oxidive (app.log, core.log; cut at 2 MB), and a backtrace in core-panic.log if the core ever panics.
- Menu > Copy Diagnostics: the version, the Mac, permissions, microphones, settings (never the key), the logs and the latest crash report, on the clipboard and in diagnostics.txt, to send when something breaks.
- The core is supervised: restarted after 1, 2 then 4 s if it stops, left stopped with a clear note after 3 stops in a minute, and restarted if it stops answering for 20 s.
- Fixed two ways the app itself could end or stall when the core stopped: a write to the stopped core (SIGPIPE) and a reader spinning at full CPU.
- Audio errors macOS raises (a microphone in an unexpected format, a device change mid-sentence) are caught and shown instead of ending the app; the microphone restarts after a device change.
- Network: planner requests are tried again on 429, 5xx and network errors; a refused key or a used-up quota is said plainly instead of a raw error.

## 0.3.6 (beta), 2026-12-17

- Choose the microphone: Settings > Voice > Microphone lists every input (system default unless you pick one). A chosen microphone that is unplugged falls back to the default, with a note.
- Steadier audio on other Macs: a fresh audio setup for each hold of Right Option (switching to AirPods or a USB mic could crash the app), a chosen input that stopped right after starting now restarts, the reply voice recovers when headphones are plugged in or out, and a stuck "Listening" after an interrupted hold is gone.
- "Nothing said" is decided from the sound level, so a spoken task is no longer dropped when its transcript arrives late; the message follows your language.
- Never closes a window or quits (cmd+w, cmd+q) in an app other than the one the task works in, unless the task names it: a browser tab that came forward mid-task was once closed.
- Shortcuts: the result is read where it appears, in the editor; running something a second time is questioned once per task (the Shortcuts demo ran its shortcut 3 times instead of 6).
- Safer reading of the selected text in apps that report their focus oddly.

## 0.3.5 (beta), 2026-12-17

Your language everywhere:
- Oxidive answers, asks and speaks in the language chosen in Settings > Voice (Vietnamese by default for vi-VN), and searches in it too: "Thời tiết Hà Nội" searches for "thời tiết Hà Nội hôm nay", not "weather Hanoi".

Voice on a new Mac:
- Says why voice did not start instead of staying silent: microphone access off (opens the right System Settings page), no microphone (Mac mini, Mac Studio), an input that will not start, or no API key yet (opens setup).
- The first hold of Right Option no longer loses your words to a permission question or the one-time privacy note: Oxidive asks after you let go, then tells you to hold the key again.
- A hold with no words in it (silence, background noise) ends with "I didn't hear a task" instead of letting the planner guess a task.
- Settings > Test voice no longer starts a task with the Gemini Live engine.

## 0.3.4 (beta), 2026-12-17

- Updates are found right away: the update check no longer reuses a cached answer from GitHub, which could hide a new version until a later check.

## 0.3.3 (beta), 2026-12-17

- A slimmer bar: about a quarter smaller, a round send button that lights up when there is text, a thin border and a soft shadow. The mode is one small button: click it or press Tab to switch between Act, Guide and Dry run; Guide and Dry run show their name in amber.
- Double-tap Option opens the bar, as well as Option+Space (Settings > Shortcuts picks one or both). Esc hides it.
- Text you have selected in the front app goes with the task, shown as a chip you can remove. Password fields are never read.
- Up and Down recall earlier tasks.
- During a task the bar can shrink to a small pill in the corner (its minimize button or the shortcut); a click or the shortcut brings it back, and it returns by itself when Oxidive needs you or the task ends.
- The bar remembers where you dragged it.
- The result card's actions (Copy, Details, Undo, Dismiss) are quiet icons with tooltips.
- The bar's buttons answer the first click even while another app is active.

## 0.3.2 (beta), 2026-12-17

- New logo: an O with a pointer breaking out of it, in the app's teal and amber.
- Setup window redesigned: progress in the header (1 of 3), one card per step with a Done or Needed badge, an icon for each permission, a key field that shows when Google rejects a key, check results with their timings, and the shortcuts drawn as keys.
- Local pointing model in one click: Settings > Planner > Download and turn on. Oxidive installs Python and MLX in its own folder, downloads the model (reusing one already on the Mac), checks that it starts and turns it on. It checks free disk space first; Remove takes it all away.

## 0.3.1 (beta), 2026-12-17

- Setup window on first run (and from the menu: Set Up Oxidive…). It shows each permission with an Allow button and updates by itself as you switch them on, offers to reopen Oxidive when Screen Recording needs it, checks a pasted Gemini key with Google before saving it to the Keychain, runs a full check (permissions, key, a real round trip to the planner and the voice model), and lets you try a first task.

## 0.3.0 (beta), 2026-12-17

- Automatic updates. Oxidive checks GitHub Releases a minute after launch and every 6 hours. A new version is installed only when its SHA-256 matches, it is signed by the same developer and notarized by Apple, and no task is running; then Oxidive relaunches. Turn it off in Settings > Updates, or use Check for Updates in the menu.
- Game mode (off by default, Settings > Behaviour). For real-time games: short waits that ignore what moves by itself, keys held for a set time, and a reflex loop that runs on the Mac and presses a key the moment something enters a box. In our jump-game test it cleared 25 of 25 obstacles, where normal mode scored 0.

## 0.2.0 (beta), 2026-12-17

- Hard tasks plan with a stronger model. Gemini Decision 2 judges each typed task (about 0.3 s); multi-step ones (several apps, dialogs, editors, searching) plan with Gemini 3.8 Flash, simple ones stay on Gemini Live. In our tests, tasks that Gemini Live got wrong (saving into a new folder, finding a moment in a video, building a Shortcut) came out right, at 2 to 4 times the time. Settings > Planner, on by default.
- Cleaner Settings and code text.

## 0.1.0 (beta), 2026-12-17

First public build.

- Command bar (Option+Space), push-to-talk (Right Option), menu-bar app.
- Gemini Live planner with a session opened as soon as the bar opens; first action usually within a second. Spoken tasks stream straight to Gemini Live.
- Controls found by their Accessibility names; local pointing model as an optional fallback.
- Tools: click (double, right), drag, type, keys, scroll, set slider values, read on-screen text, open apps and addresses, draw (Guide mode), ask you.
- Act, Guide and Dry run modes; Background mode that leaves your pointer free.
- Instant commands without the planner, in English and Vietnamese.
- Replay a recorded task without the model.
- Undo for typing and switches; per-step flight recorder.
- Spoken replies with a streamed Gemini voice or the Mac's voice.
- Optional confirmations, private mode, excluded apps, action limit, stuck detection.
- Other planners: any OpenAI-compatible API, including local models.
- MCP server (`oxidive-core mcp`) for other agents.

Known limits: complex editors (for example the Shortcuts editor) can take many steps or miss a step; Save dialogs sometimes need a second try; only the main display is used.
