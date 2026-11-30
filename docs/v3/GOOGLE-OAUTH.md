# Google OAuth client для входа в MangaDL

Нужен для живого входа через Google (спека S1 §7). Делается один раз в
Google Cloud Console под аккаунтом администратора. Оплата и привязка
карты не нужны.

Итог — **OAuth client типа «Desktop app»** в режиме **Testing**. Его
`client_id` нужен серверу (`MANGADL_GOOGLE_CLIENT_ID`) и клиенту, а
`client_secret` нужен только клиенту.

## 1. Проект

1. Открой <https://console.cloud.google.com/> и войди своим Google-аккаунтом.
2. Вверху слева нажми на выбор проекта, затем **New project**.
3. Project name: `MangaDL`, Location — оставь «No organization». **Create**.
4. Дождись уведомления и выбери проект `MangaDL` в том же переключателе.
   Дальше всё делается внутри него.

## 2. Экран согласия (Google Auth Platform)

1. Меню ☰ → **APIs & Services** → **OAuth consent screen**. Консоль
   откроет раздел **Google Auth Platform**. Нажми **Get started**.
2. **App information:** App name — `MangaDL`, User support email — твой
   адрес. **Next**.
3. **Audience:** выбери **External**. **Next**.
4. **Contact information:** твой email. **Next**.
5. Отметь согласие с User Data Policy → **Continue** → **Create**.

Логотип и домены **не загружай**: логотип требует проверки бренда, а
для режима Testing он не нужен.

## 3. Кто может входить (Testing)

1. В левом меню Google Auth Platform открой **Audience**.
2. Publishing status должен быть **Testing**. **Не нажимай «Publish app»**.
3. В блоке **Test users** нажми **+ Add users** и введи Gmail-адреса тех,
   кто будет пользоваться MangaDL. Себя тоже добавь. Лимит — 100 адресов.
   **Save**.

Войти смогут только эти адреса, остальные увидят «Access blocked». Этот
список дублируется allowlist'ом на сервере
(`mangadl-server admin allow <email>`), поэтому нового друга добавляешь
в обоих местах.

В режиме Testing Google выдаёт refresh-токены на 7 дней. Нам это не
мешает: Google используется только в момент входа, дальше работает своя
сессия сервера (180 дней, скользящая).

## 4. Разрешения (scopes)

1. В левом меню открой **Data Access** → **Add or remove scopes**.
2. Отметь три строки:
   - `openid`
   - `.../auth/userinfo.email`
   - `.../auth/userinfo.profile`
3. **Update** → внизу страницы **Save**.

Это несекретные scopes, проверка Google для них не нужна. Включать
какие-либо API в «Library» тоже не нужно.

## 5. Сам client

1. В левом меню открой **Clients** → **+ Create client**.
2. Application type: **Desktop app**. Не выбирай «Web application», с ним
   будет ошибка `redirect_uri_mismatch`.
3. Name: `MangaDL Desktop`. **Create**.
4. Откроется окно с **Client ID** и **Client secret**. Сразу нажми
   **Download JSON**. Google показывает secret новых клиентов только при
   создании, и потом его не посмотреть: придётся пересоздать secret.

Redirect URI настраивать не нужно: Desktop-клиент сам принимает
`http://127.0.0.1:<любой порт>`, на котором приложение ловит ответ.

## 6. Куда положить

- JSON **не клади в репозиторий**. Сохрани его вне проекта, например
  `C:\Users\ampro\.mangadl-secrets\google-oauth-desktop.json`.
- Передай оркестратору путь к файлу. `client_id` можно написать прямо в
  чат, он не секрет.
- Как значения попадают в сборку и на сервер:
  - сервер — `MANGADL_GOOGLE_CLIENT_ID` в окружении systemd-юнита;
  - клиент — `client_id` и `client_secret` подставляются при сборке из
    переменных окружения, а не из кода. По документации Google secret
    Desktop-клиента не считается секретом, но в git ему всё равно не место.

## 7. Android (S5) — создано 2026-11-30

Оба client созданы (Web `MangaDL Web app`, Android с SHA-1 релизного ключа),
файлы — в `~/.mangadl-secrets/google-oauth-web.*` и `google-oauth-android.*`.
Web Client ID — в `MANGADL_GOOGLE_CLIENT_IDS` на сервере и в сборке APK
(`MANGADL_GOOGLE_WEB_CLIENT_ID=… ./scripts/android-apk.sh aarch64`).

Вход на телефоне идёт через Credential Manager (D48), ему нужны ещё два
client в том же проекте. Создадим их, когда дойдём до S5:

- **Web application** (имя `MangaDL Web`, redirect URI не нужны). Его
  Client ID попадёт в `aud` токена телефона, поэтому сервер принимает
  список `aud`: Desktop + Web.
- **Android**: package name `dev.mangadl.app` и SHA-1 ключа подписи APK
  (`keytool -list -v -keystore <файл>`), отдельно для отладочного и
  релизного ключа.

Проект, экран согласия и список test users общие.

## Частые ошибки

| Что видно | Причина |
| --- | --- |
| «Access blocked: MangaDL has not completed the Google verification process» | email не добавлен в Test users |
| `redirect_uri_mismatch` | client создан как «Web application», а не «Desktop app» |
| `disallowed_useragent` | вход открыт во встроенном webview, а не в системном браузере (у нас так не делается) |
| `invalid_client` | опечатка в client_id/secret или secret пересоздан |
| Сервер отвечает 403 «аккаунт не допущен» | Google пустил, но email нет в allowlist сервера |
