# Сообщение о проблеме безопасности

Мы проверяем сообщения для последней предварительной версии. Для экспериментального клиента пока нет гарантированных сроков исправления или отдельной ветки долгосрочной поддержки.

1. Если в репозитории есть кнопка **Security → Report a vulnerability**, используйте [приватный отчёт GitHub](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/report-privately).
2. Если кнопки нет, создайте задачу с названием «Нужен закрытый канал для отчёта». Не помещайте в неё детали проблемы. Дождитесь ответа сопровождающего.
3. В приватном отчёте достаточно указать версию Windows и AyuRust, затронутую функцию, ожидаемое поведение и безопасный пример на вымышленных данных.

Не публикуйте ключи, профиль, QR входа, пароли, одноразовые коды, номера, личные ссылки, дампы памяти или содержимое переписки. Не присылайте их и в приватном отчёте. Для проверки используйте деморежим или собственные тестовые данные.

Если в открытом доступе оказался действующий сеанс, проверьте устройства в Telegram и завершите подозрительные сеансы. Удаление файла из последнего коммита не удаляет предыдущие копии из истории Git.

## Reporting in English

Please use **Security → Report a vulnerability** if available. Otherwise open a public issue requesting a private reporting channel, without technical details. Keep all account data, API credentials, codes, session files, memory dumps and private conversations out of reports. Include the affected version and a minimal reproduction using synthetic data.
