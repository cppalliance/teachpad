# Expert review

> You just jump to a page, and then you record, you give some notes, you keep going, and then when you exit, or maybe there’ll be a save button, it’ll create one Markdown file, and then for each page that has notes, it’ll have, like, nicely formatted notes.

Run `teachpad.exe --review` with a library or pack. Skip gates and jump to any page in a review-aware website, keeping student progress separate. Bind each typed or dictated comment to the page where it was submitted. Preserve the original words locally as soon as possible and use **Save review** to organize the annotated pages into one Markdown document. A failed model call should leave useful notes. In both modes, the author can supply system guidance and a user prefix for the actual page on each tutor turn.

Test normal student gates, review navigation, page identity through delayed dictation, restart and retry, generated and fallback reports, and the separation between tutor input and displayed user text.

## Results and differences

The Windows release build and browser host both support review for packaged websites. An isolated browser run submitted two comments on different pages, advanced past an unanswered activity and produced one Gemini-formatted report in page order. Both notes survived reload. Automated tests cover delayed speech, retries, failed formatting, concurrent writes, page guidance and normal student behavior.

We chose an explicit Save review action for model formatting. Each accepted comment already updates the local Markdown and a recovery journal so closing the window requires no model call. Navigation remains with the website. It receives a review flag and uses an independent checkpoint. Older websites need to opt in to skip gates. Local JSON scripts have no website bridge and reject review mode.
