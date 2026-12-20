<script lang="ts">
  import Languages from "@lucide/svelte/icons/languages";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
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
    apiId = $state<number>(),
    hash = $state(""),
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
  let labels = $derived<Record<string, string>>({
    starting: t("Подключение…", "Connecting…"),
    error: t("Не удалось подключиться", "Unable to connect"),
    api: t("Подключение Telegram", "Connect Telegram"),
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
    return update("login", { mode: stage, value, apiId, hash });
  }
</script>

<div class="login">
  <header>
    <div class="brand"><img src="/logo.svg" alt="" />LinkiDrive</div>
    <button class="pill" onclick={() => (lang = lang === "ru" ? "en" : "ru")}
      ><Languages />{lang === "ru" ? "Русский" : "English"}</button
    >
  </header>
  <main>
    <section class="art">
      <img src="/drive.svg" alt="" />
      <h2>{t("Ваше личное облако", "Your personal cloud")}</h2>
      <p>
        {t(
          "Файлы шифруются на устройстве и хранятся в вашем приватном канале Telegram.",
          "Files are encrypted on your device and stored in your private Telegram channel.",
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
          {#if stage === "api"}
            <div class="symbol"><KeyRound /></div>
          {/if}
          <h1>{labels[stage]}</h1>
          {#if stage === "api"}
            <p>
              {t(
                "Введите данные приложения LinkiApps из раздела API development tools на my.telegram.org.",
                "Enter your LinkiApps credentials from API development tools at my.telegram.org.",
              )}
            </p>
            <label class="field"
              >API ID<input
                required
                type="number"
                min="1"
                max="2147483647"
                bind:value={apiId}
                placeholder={t("Числовой идентификатор", "Numeric ID")}
              /></label
            >
            <label class="field"
              >API Hash<input
                required
                type="password"
                pattern="[a-fA-F0-9]{32}"
                autocomplete="off"
                bind:value={hash}
                placeholder={t("32 символа", "32 characters")}
              /></label
            >
            <small
              ><LockKeyhole size={16} />{t(
                "Хранятся в системном хранилище паролей",
                "Saved in your system credential store",
              )}</small
            >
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
                placeholder={stage === "phone" ? "+7 000 000 00 00" : ""}
                autocomplete="off"
                bind:value
              /></label
            >
          {/if}
          {#if !["starting", "qr"].includes(stage)}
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
          {#if stage === "error"}<button
              class="wide"
              type="button"
              onclick={() => update("state", { manual: true })}
              >{t("Настроить API", "Configure API")}</button
            >{/if}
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
