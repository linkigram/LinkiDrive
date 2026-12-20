import { invoke } from "@tauri-apps/api/core";
import {
  themeFromSourceColor,
  argbFromHex,
  hexFromArgb,
} from "@material/material-color-utilities";
export type T = (ru: string, en: string) => string;
export interface Entry {
  id: string;
  name: string;
  size: number;
  folder: boolean;
  favorite: boolean;
  parent: string;
  date: number;
  parts: number;
}
export interface Job {
  id: string;
  name: string;
  size: number;
  done: number;
  speed: number;
  upload: boolean;
  status: string;
  error: string;
}
export interface Auth {
  stage: string;
  link?: string;
  resend?: boolean;
  wait?: number;
  profile?: { name: string; premium: boolean };
  key?: string;
}
export const call = <R = void>(op: string, args: object = {}) =>
  invoke<R>("request", { op, args });
export function size(bytes: number) {
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  const i =
    bytes > 0 ? Math.min(4, Math.floor(Math.log(bytes) / Math.log(1024))) : 0;
  return +(bytes / 1024 ** i).toFixed(i ? 1 : 0) + " " + units[i];
}
export function palette(accent: string, mode: string) {
  const dark = mode != "light",
    theme = themeFromSourceColor(argbFromHex(accent)),
    scheme = theme.schemes[dark ? "dark" : "light"].toJSON();
  const css = document.documentElement.style;
  for (const [key, value] of Object.entries(scheme))
    css.setProperty("--" + key, hexFromArgb(value));
  for (const [key, tone] of Object.entries({
    canvas: dark ? 7 : 96,
    panel: dark ? 12 : 100,
    sub: dark ? 17 : 94,
    edge: dark ? 27 : 88,
    hover: dark ? 21 : 91,
  }))
    css.setProperty(
      "--" + key,
      mode == "amoled" && ["canvas", "panel"].includes(key)
        ? "#000"
        : hexFromArgb(theme.palettes.neutral.tone(tone)),
    );
  css.colorScheme = dark ? "dark" : "light";
}
export function filtered(
  items: Entry[],
  page: number,
  parent: string,
  query: string,
  order: string,
  desc: boolean,
) {
  const q = query.trim().toLocaleLowerCase();
  const arr = items.filter((i) =>
    q
      ? i.name.toLocaleLowerCase().includes(q)
      : page === 3
        ? i.favorite
        : page === 2 || page === 0
          ? !i.folder
          : i.parent === parent,
  );
  const collator = new Intl.Collator(undefined, {
    numeric: true,
    sensitivity: "base",
  });
  arr.sort(
    (a, b) =>
      Number(b.folder) - Number(a.folder) ||
      (desc ? -1 : 1) *
        (order === "name"
          ? collator.compare(a.name, b.name)
          : order === "size"
            ? a.size - b.size
            : a.date - b.date),
  );
  return page === 0 && !q ? arr.slice(0, 20) : arr;
}
export function pathTo(items: Entry[], id: string) {
  const map = new Map(items.map((i) => [i.id, i]));
  let p = map.get(id);
  const path: Entry[] = [];
  while (p && path.length < items.length) {
    path.unshift(p);
    p = map.get(p.parent);
  }
  return path;
}
export function explain(t: T, msg: string) {
  if (msg.startsWith("TD_400/") && msg !== "TD_400/setTdlibParameters")
    return (
      t("Telegram отклонил запрос", "Telegram rejected the request") +
      " (" +
      msg +
      ")."
    );
  const errors: Record<string, string> = {
    MTPROTO_CLUSTER_INVALID: t(
      "Telegram отклонил передачу. Смените режим TG WS Proxy и нажмите «Продолжить».",
      "Telegram rejected the transfer. Toggle TG WS Proxy and resume.",
    ),
    PROXY_START: t("TG WS Proxy недоступен. Включено прямое подключение.", "TG WS Proxy unavailable. Using a direct connection."),
    SESSION_BUSY: t(
      "База сессии занята. Завершите другую копию LinkiDrive и повторите попытку.",
      "The session is in use. Quit the other LinkiDrive client and retry.",
    ),
    "TD_400/setTdlibParameters": t(
      "Не удалось открыть сессию. Проверьте, не запущена ли другая версия LinkiDrive.",
      "Could not open session. Check for another instance of LinkiDrive.",
    ),
    API_ID_INVALID: t(
      "Ошибка настройки Telegram API. Обратитесь к разработчику.",
      "Telegram API configuration error. Contact the developer.",
    ),
    KEY: t("Неверный формат ключа.", "Invalid recovery key."),
    RECOVERY: t(
      "Не удалось прочитать журнал. Проверьте ключ и подключение.",
      "Cannot read the journal. Check the key and connection.",
    ),
    CHANNEL_UNAVAILABLE: t(
      "Сохранённый канал пока недоступен. Проверьте подключение и повторите вход.",
      "Your saved channel is currently unavailable. Check your connection and retry.",
    ),
    MULTIPLE_CHANNELS: t(
      "Найдено несколько хранилищ LinkiDrive. Требуется выбрать канал.",
      "Multiple LinkiDrive channels were found.",
    ),
    PRIVATE: t(
      "Канал должен быть приватным и без других участников.",
      "Keep the channel private with no other members.",
    ),
    PARENT: t(
      "Нельзя переместить папку в себя или её подпапку.",
      "Cannot move a folder inside itself or a descendant.",
    ),
    NAME: t("Проверьте имя файла или папки.", "Invalid file or folder name."),
    INTEGRITY: t(
      "Не удалось проверить целостность данных. Проверьте ключ.",
      "Data authentication failed. Check your key.",
    ),
    EXISTS: t(
      "Файл уже существует. Выберите другую папку.",
      "File already exists. Choose another directory.",
    ),
    BUSY: t("Сначала приостановите передачи.", "Pause transfers first."),
    CHANGED: t(
      "Исходный файл изменился. Добавьте его заново.",
      "Source file changed. Add it again.",
    ),
    ORPHAN: t(
      "Запись удалена, но в канале остались части файла.",
      "Entry deleted. Some parts remain in the channel.",
    ),
    PHONE_CODE_INVALID: t("Неверный код.", "Invalid code."),
    PASSWORD_HASH_INVALID: t("Неверный пароль.", "Invalid password."),
    PHONE_NUMBER_INVALID: t(
      "Проверьте номер телефона.",
      "Check your phone number.",
    ),
  };
  return errors[msg] || msg;
}
