# Рабочие аккаунты в PolyMAS Studio

Организатор открывает гибридный прогон в локальном Studio. Сотрудник работает через защищённую страницу с собственным корпоративным входом. В настройках прогона организатор назначает роли точные значения OIDC `sub`, полученные у администратора того же клиента IdP. Грейд описывает место в команде. Доступ ограничен прогоном и текущим каналом назначенного участника.

## Подключение одного корпоративного OIDC tenant

1. Создайте OIDC web client в корпоративном tenant. Redirect URI указывает на `https://<ваш-домен>/oauth2/callback`. Настройте OAuth2 Proxy с одним доверенным issuer, нужной корпоративной группой, `--provider=oidc --code-challenge-method=S256 --insecure-oidc-skip-nonce=false --reverse-proxy --set-xauthrequest` и защищёнными cookies. Для приватного локального соединения добавьте `--trusted-proxy-ip=127.0.0.1/32`. Проверьте, что заголовок `X-Auth-Request-User` содержит именно `sub`. [Параметры OAuth2 Proxy](https://oauth2-proxy.github.io/oauth2-proxy/configuration/overview/)
2. Задайте процессу PolyMAS `POLYMAS_PARTICIPANT_ORIGIN=https://<ваш-домен>` и `POLYMAS_PARTICIPANT_RELAY_KEY` с отдельно сгенерированным ключом не короче 48 букв или цифр. Передайте этот ключ только внутреннему HTTPS-прокси. Службу PolyMAS оставьте на loopback. Установите для HTTPS-прокси TLS-сертификат и приватную конфигурацию.
3. Откройте в Studio «Сценарии команды → Гибридный прогон → Рабочие аккаунты участников». Назначьте место и отправьте сотруднику ссылку с экрана. После входа он увидит чат своей подкоманды, а на своём ходе сможет передать результат или решение.

## Маршруты HTTPS-прокси

Следующий фрагмент для Nginx относится к блоку TLS `server`. Подставьте локальные порты OAuth2 Proxy и PolyMAS. Файл `/etc/nginx/polymas-relay.conf` содержит одну директиву `proxy_set_header X-PolyMAS-Relay <ключ>;` и читается только администратором и процессом прокси. [Документация интеграции Nginx](https://oauth2-proxy.github.io/oauth2-proxy/configuration/integrations/nginx/)

```nginx
location /oauth2/ {
    proxy_pass http://127.0.0.1:4180;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-Proto https;
    proxy_set_header X-Forwarded-Host $host;
    proxy_set_header X-Forwarded-For $remote_addr;
    proxy_set_header X-Auth-Request-Redirect https://$host$request_uri;
    proxy_set_header X-PolyMAS-Relay "";
    proxy_set_header X-PolyMAS-Subject "";
}

location = /oauth2/auth {
    internal;
    proxy_pass http://127.0.0.1:4180;
    proxy_pass_request_body off;
    proxy_set_header Content-Length "";
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-Proto https;
    proxy_set_header X-Forwarded-For $remote_addr;
    proxy_set_header X-PolyMAS-Relay "";
    proxy_set_header X-PolyMAS-Subject "";
}

location ~ ^/(participate/[^/]+|participate\.js|api/study-participant/[^/]+(/export)?)$ {
    auth_request /oauth2/auth;
    error_page 401 = /oauth2/sign_in;
    auth_request_set $polymas_subject $upstream_http_x_auth_request_user;
    proxy_set_header X-PolyMAS-Subject $polymas_subject;
    proxy_set_header Authorization "";
    proxy_set_header Cookie "";
    include /etc/nginx/polymas-relay.conf;
    proxy_pass http://127.0.0.1:8787;
}

location / {
    return 404;
}
```

Studio показывает подтверждённую роль участника, а журнал маркирует его действие как «Человек». В пределах назначенного канала доступен его собственный экспорт. Управление прогонами и общие отчёты доступны организатору через локальное приложение.
