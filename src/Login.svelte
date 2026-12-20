<script lang="ts">
  import Connection from "./Connection.svelte";
  import Power from "@lucide/svelte/icons/power";
  import { call } from "./model";
  import Languages from "@lucide/svelte/icons/languages";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import QrCode from "@lucide/svelte/icons/qr-code";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import QRCode from "qrcode";
  import type { Auth, T } from "./model";
  let {
    auth,
    t,
    lang = $bindable(),
    busy,
    update,
  }: {
    auth: Auth;
    t: T;
    lang: string;
    busy: boolean;
    update: (op?: string, args?: object) => Promise<void>;
  } = $props();
  let stage = $derived(auth.stage),
    value = $state(""),
    qr = $state("");
  $effect(() => {
    const url = auth.link;
    if (url)
      QRCode.toDataURL(url, { width: 224, margin: 2 }).then(
        (data) => (qr = data),
      );
  });
  $effect(() => {
    if (stage) value = "";
  });
  let seconds = $state(0);
  $effect(() => {
    const wait = auth.wait ?? 0;
    seconds = wait;
    if (wait <= 0 || !auth.resend) return;
    let left = wait;
    const handle = setInterval(() => {
      seconds = --left;
      if (!left) clearInterval(handle);
    }, 1000);
    return () => clearInterval(handle);
  });
  let labels = $derived<Record<string, string>>({
    starting: t("Подключение…", "Connecting…"),
    error: t("Не удалось подключиться", "Unable to connect"),
    unconfigured: t(
      "Сборка без доступа к Telegram",
      "Telegram is not configured",
    ),
    phone: t("Вход по телефону", "Sign in by phone"),
    qr: t("Вход по QR-коду", "Scan the QR code"),
    code: t("Код подтверждения", "Confirmation code"),
    password: t("Пароль двухэтапной проверки", "Two-step verification"),
    email: t("Электронная почта", "Email address"),
    emailCode: t("Код из письма", "Email code"),
    create: t("Создать хранилище", "Create your drive"),
    restore: t("Восстановление", "Restore your drive"),
    backup: t("Ключ восстановления", "Recovery key"),
    closed: t("Вы вышли из аккаунта", "Signed out"),
    unsupported: t(
      "Нужен официальный клиент Telegram",
      "Use the official Telegram client",
    ),
  });
  function submit() {
    if (stage === "backup" || stage === "error") return update();
    if (stage === "closed" || stage === "unsupported") return update("restart");
    if (stage === "create") return update("create");
    if (stage === "restore") return update("restore", { key: value });
    return update("login", { mode: stage, value });
  }
</script>

<div class="login">
  <header>
    <div class="brand"><img src="/logo.svg" alt="" />LinkiDrive</div>
    <div class="login-tools">
      <button class="pill" onclick={() => (lang = lang === "ru" ? "en" : "ru")}
        ><Languages />{lang === "ru" ? "Русский" : "English"}</button
      >
      <button
        class="icon-button"
        title={t("Закрыть LinkiDrive (Ctrl+Q)", "Quit LinkiDrive (Ctrl+Q)")}
        onclick={() => call("quit")}><Power /></button
      >
    </div>
  </header>
  <main>
    <section class="art">
      <img src="/drive.svg" alt="" />
      <h2>{t("Ваше личное облако", "Your personal cloud")}</h2>
      <p>
        {t(
          "LinkiDrive шифрует файлы на устройстве и сохраняет их в вашем приватном канале через Telegram API.",
          "LinkiDrive encrypts files on your device and stores them in your private channel via the Telegram API.",
        )}
      </p>
    </section>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      {#key stage}
        <div class="enter">
          {#if stage === "unconfigured"}
            <div class="symbol"><KeyRound /></div>
          {/if}
          <h1>{labels[stage]}</h1>
          {#if stage === "phone"}<p>
              {t(
                "Укажите номер телефона, привязанный к вашему аккаунту Telegram.",
                "Enter the phone number linked to your Telegram account.",
              )}
            </p>{/if}
          {#if stage === "unconfigured"}
            <p>
              {t(
                "Запросите у разработчика сборку LinkiDrive с настроенным доступом к Telegram API. Вводить собственные ключи не нужно.",
                "Ask the developer for a LinkiDrive build configured for the Telegram API. You do not need personal API credentials.",
              )}
            </p>
          {:else if stage === "create"}
            <p>
              {t(
                "LinkiDrive создаст приватный канал в вашем аккаунте Telegram. Не меняйте название, описание и состав участников.",
                "LinkiDrive will create a private channel in your Telegram account. Keep its title, description and membership unchanged.",
              )}
            </p>
          {:else if stage === "backup"}
            <p>
              {t(
                "Сохраните этот ключ отдельно. Без него восстановить файлы на другом устройстве невозможно.",
                "Save this key separately. You need it to restore your files on another device.",
              )}
            </p>
            <textarea readonly value={auth.key}></textarea>
          {:else if stage === "qr"}
            <p>
              {t(
                "Откройте Telegram → Настройки → Устройства → Подключить устройство.",
                "Open Telegram → Settings → Devices → Link Desktop Device.",
              )}
            </p>
            {#if qr}<img class="qr" src={qr} alt="QR" />{/if}
          {:else if stage === "starting"}<LoaderCircle class="spin" />
          {:else if !["closed", "unsupported", "error"].includes(stage)}
            <label class="field"
              >{stage === "restore"
                ? t("Ключ восстановления", "Recovery key")
                : stage === "phone"
                  ? t("Номер с кодом страны", "Phone with country code")
                  : labels[stage]}
              <input
                required
                type={stage === "password" || stage === "restore"
                  ? "password"
                  : stage === "email"
                    ? "email"
                    : stage === "phone"
                      ? "tel"
                      : "text"}
                placeholder={stage === "phone"
                  ? lang === "ru"
                    ? "+7 000 000-00-00"
                    : "+1 000 000 0000"
                  : ""}
                autocomplete="off"
                bind:value
              /></label
            >
          {/if}
          {#if !["starting", "qr", "unconfigured"].includes(stage)}
            <button disabled={busy} class="primary wide" type="submit"
              >{stage === "backup"
                ? t("Ключ сохранён", "I saved my key")
                : stage === "error"
                  ? t("Повторить", "Retry")
                  : stage === "create"
                    ? t("Создать канал", "Create channel")
                    : t("Продолжить", "Continue")}{#if busy}<LoaderCircle
                  class="spin"
                />{:else}<ArrowRight />{/if}</button
            >
          {/if}
          {#if stage === "phone"}<button
              disabled={busy}
              class="tonal wide"
              type="button"
              onclick={() => update("login", { mode: "qr" })}
              ><QrCode />{t("Войти по QR-коду", "Use QR code")}</button
            >{/if}
          {#if ["phone", "code", "qr", "password", "error"].includes(stage)}
            <Connection {t} />
          {/if}
          {#if auth.resend && ["code", "emailCode"].includes(stage)}
            <button
              type="button"
              class="wide"
              disabled={busy || seconds > 0}
              onclick={() => update("login", { mode: "resend" })}
              >{t("Отправить код ещё раз", "Resend code")}
              {seconds > 0 ? " · " + seconds : ""}</button
            >
          {/if}
          {#if ["qr", "code", "email", "emailCode", "password"].includes(stage)}
            <button
              type="button"
              class="wide"
              disabled={busy}
              onclick={() => update("logout")}
              >{t("Начать вход заново", "Start over")}</button
            >
          {/if}
          {#if ["restore", "create"].includes(stage)}<button
              class="wide"
              type="button"
              onclick={() => update("logout")}>{t("Выйти", "Sign out")}</button
            >{/if}
        </div>
      {/key}
    </form>
  </main>
  <footer>
    <span>LinkiApps · 0.1.0</span><small
      ><ShieldCheck />{t(
        "Telegram не гарантирует бессрочную сохранность данных. Храните резервные копии.",
        "Telegram does not guarantee permanent storage. Keep backups.",
      )}</small
    >
  </footer>
</div>
