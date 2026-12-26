// Only a player needs a socket. Library browsing stays independent of chat.
import "./tokens.css";
import "./layout.css";
import { ChatView } from "./chat/chat-view";
import { showLibrary } from "./home/library";
import { LessonBar } from "./lesson-bar";
import { PageView } from "./page/page-view";
import { Website } from "./page/website";
import type { ShowPlace } from "./page/page-view";
import type { SendFrame } from "./protocol";
import { Socket, socketUrl } from "./socket";

function start(): void {
  const pagePane = document.querySelector<HTMLElement>("main.textbook");
  const chatPane = document.querySelector<HTMLElement>("aside.tutor");
  if (pagePane === null || chatPane === null) {
    throw new Error("index.html is missing the page pane or the chat pane");
  }
  const review =
    document.querySelector('meta[name="teachpad-review"]') !== null;
  if (document.querySelector('meta[name="teachpad-home"]')) {
    chatPane.remove();
    showLibrary(pagePane, review);
    return;
  }
  const send: SendFrame = (frame) => {
    socket.send(frame);
  };
  const chat = new ChatView(chatPane, {
    send,
    review,
    page: () => (page instanceof Website ? page.context() : undefined),
    now: () => new Date(),
    copy: (text) => navigator.clipboard.writeText(text),
  });
  const navigation = new LessonBar((direction) => page.navigate(direction));
  document.body.append(navigation.element, chat.status.element);
  const place: ShowPlace = (chapter, section) => {
    chat.setPlace(chapter, section);
  };
  const page = document.querySelector('meta[name="teachpad-lesson"]')
    ? new Website(pagePane, navigation, place, review)
    : new PageView(pagePane, send, navigation, place);
  const socket = new Socket(
    socketUrl(),
    (frame) => {
      if (frame.type === "page") {
        page.show(frame);
      } else {
        chat.show(frame);
      }
    },
    (retry) => chat.offline(retry),
  );
  socket.connect();
}

start();
