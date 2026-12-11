# Continuidade do RACES Suporte e RACES Técnico

Posição em 11/12/2026. Cliente Windows em [arraialnet/races-suporte](https://github.com/arraialnet/races-suporte/tree/races-v2), branch `races-v2`, revisão funcional `a3499c0e94a292ae6a4cad7ded05f56736bee510`. Servidor em [arraialnet/races-suporte-server](https://github.com/arraialnet/races-suporte-server/tree/races-v2), mesma branch, checkout no Oracle atualizado para `f8497c5c5574309d9690cf115ef2e7d0893810ff` (base anterior `5a16c9ca2`, sem recompilar API ou relay nesta etapa). Este registro está no cliente. As configurações locais da VPS não estão todas no Git.

**Ponto de retomada.** As duas compilações corrigidas passaram. Falta abrir os novos binários no Windows, comparar com a referência aprovada e demonstrar uma sessão real. A primeira entrega V2 foi rejeitada pelo usuário pela aparência de ambos os aplicativos. Ele ainda não aprovou a correção. A sincronização TLS foi instalada e verificada. Não repetir a instalação.

## Orientações do usuário

- Trabalhar em português, assumir a continuidade e avançar sem pedir “siga” a cada etapa. Relatar resultados verificáveis, bloqueios e decisões que realmente dependem dele.
- O usuário administra o DNS em VPS com cPanel e executa os comandos SSH no Oracle. Fornecer blocos curtos, copiáveis e com o resultado esperado. Nunca pedir senha, token, código MFA, chave privada, arquivo de ambiente ou conteúdo do ACME. Não presumir acesso direto ao servidor.
- Preservar a identidade visual aprovada nas duas aplicações. A referência é o Suporte V1 em Flutter, com marca horizontal oficial e ícone circular RACES, fundo cinza-claro, cartões brancos arredondados, azul, números grandes, divisórias finas, estado legível e rodapé com site e Sobre. Conferir a aplicação aberta antes de declarar que ficou igual. Não divulgar capturas antigas com códigos ou senhas.
- Manter dois executáveis portáteis separados para Windows x64, com papéis, dados e extração independentes. O cliente recebe suporte e decide se autoriza. O técnico deve ter atendimento RACES por código e conexões RustDesk convencional por ID nos servidores público e próprio.
- Preservar os serviços já hospedados no Oracle e o RustDesk convencional. Não trocar o Traefik, ocupar suas portas, expor endpoints internos ou recriar a infraestrutura para corrigir uma tela.

## Fluxo e decisões técnicas

O projeto deriva do RustDesk. A versão do produto exibida é 1.0. V2 identifica a linha de desenvolvimento e o fluxo de autorização. O repositório é público. A autorização não pode depender do sigilo do código, de um ID ou de uma chave pública conhecida.

1. O técnico se autentica com e-mail, senha e MFA/TOTP. O primeiro técnico foi cadastrado segundo o usuário. Não é necessário repetir a matrícula para testar o login.
2. O técnico gera um código de seis dígitos, de uso único e válido por 600 segundos. O cliente o digita no Suporte, vê a identificação do técnico e pode recusar ou autorizar. A implementação do servidor limita a sessão autorizada a duas horas. Não restaurar o antigo fluxo de ID e senha temporária ao recuperar o visual.
3. A API associa as pontas à sessão. O relay usa TLS, desafio e prova de posse com autorização vinculada à sessão. O código de atendimento não é credencial de transporte. A chave pública do emissor está no workflow. A chave privada fica no servidor. Não confundir a chave do emissor com a chave do RustDesk convencional.
4. O técnico inicia o atendimento após autorização. Há caminhos para abrir a janela remota, encerrar e revogar. Distinguir autorização, canal seguro, liberação de controle e sessão efetivamente utilizável. Falhas de validação devem impedir o acesso. Não reativar hospedagem permanente ou atalhos legados no Suporte.
5. A compatibilidade convencional fica separada. Conferir a presença das variáveis de Actions `RACES_LEGACY_HOST` e `RACES_LEGACY_KEY` antes de concluir que o modo próprio funciona. Seus valores não foram confirmados. O documento `docs/RACES-AUTH.md` do servidor é a especificação inicial, inclusive com propostas para HBBS. A seção de estado está desatualizada e não comprova a implementação de cada requisito.

## Onde editar e o que mudou

| Área | Arquivos e decisões |
| --- | --- |
| Referência aprovada | `flutter/lib/desktop/pages/desktop_home_page.dart` em `buildRacesSupport`, `flutter/lib/common.dart` e `flutter/assets/races-{horizontal,compact,circular}.png`. V1 em `4a1e718`, [compilação histórica](https://github.com/arraialnet/races-suporte/actions/runs/48278207093). |
| Interfaces ativas | `src/ui.rs` carrega diretamente `src/ui/races_customer.html` e `src/ui/races_technician.html` via Sciter. Os controladores estão nos arquivos Rust de mesmo nome. Editar apenas Flutter não muda os pacotes V2. |
| Restauração visual | Os dois HTML incorporam o PNG horizontal original, cartões com raio de 12 px, fundo `#F1F5F9`, azul `#3051A3`, marca de 240 × 77, rodapé e Sobre. Dimensões de referência de 460 × 570 para Suporte e 460 × 700 para Técnico, centralizadas conforme escala e área útil. A altura do Técnico é uma adaptação para login e painel. O último ajuste retirou texto redundante do Suporte. |
| Cliente e transporte | `src/races_api.rs`, `src/races_attendance.rs`, `src/races_relay.rs`, `src/ui/races_customer.rs` e `src/ui/races_technician.rs`. Ver estados, consentimento, expiração, abertura da sessão e revogação antes de alterar eventos. |
| Compilação | `.github/workflows/races-portable.yml` cria os pacotes por papel, valida a DLL Sciter por SHA-256, gera o ícone em `res/icon.ico` e usa `res/inline-sciter.py` e `libs/portable/generate.py`. `.github/workflows/races-v2-check.yml` verifica Rust. `races-windows.yml` é a referência anterior. Ler `AGENTS.md`, manter mudanças pequenas e não regenerar a ponte Flutter. |
| API do servidor | `api/public/index.php`, `internal.php` no mesmo diretório, `api/src/{TechnicianAuth,RateLimiter,SessionStore,EndpointProof,GrantIssuer}.php`, migrações `api/schema/001_*` a `003_*`, cadastro e limpeza em `api/bin/`. Consultar `api/README.md` e `api/tests/`. |
| Relay e implantação | No servidor, `src/relay_server.rs`, `deploy/compose.yml`, `deploy/compose.legacy.yml`, `deploy/Dockerfile.api`, `deploy/Dockerfile.relay`, `deploy/haproxy.cfg.example`, `deploy/PROXY.md` e `deploy/README.md`. O exemplo não substitui a configuração operacional. |

### Histórico útil para investigação

- Cliente, `a9948debd` separou papéis e configurações, `ebdbe266f` adicionou os três modos do técnico, `88761d4dd`, `b7c0d1df6` e `efe30610e` restringiram entrada legada e exigiram aprovação local.
- Cliente, `60a79d8a1` e `96779e6ba` separaram marca e extração. `ec58620ff` registrou a dependência TLS. `dcf91e739` preparou os pacotes separados.
- [309f369a7](https://github.com/arraialnet/races-suporte/commit/309f369a7089b10d749048510ceb513006d62068) configurou os destinos Oracle e a verificação dos pacotes. [3664357ad](https://github.com/arraialnet/races-suporte/commit/3664357adb188d0b4597d5020704640df44740df) alterou os dois HTML e o workflow para recuperar a identidade. [a3499c0e9](https://github.com/arraialnet/races-suporte/commit/a3499c0e94a292ae6a4cad7ded05f56736bee510) compactou a entrada do código.
- Servidor, `f4262a462` preparou validação ARM64, `2d762e6aa` e `a97eb2319` documentaram o proxy, `b50ed6c80` separou compatibilidade, `0cff8d50c` desativou console legado no relay autenticado, `263b84a10` acrescentou testes ARM64 e `5a16c9ca2` ajustou o build SQLx e a exclusão de arquivos de ambiente.

## Compilação, testes e entregáveis

Na revisão `a3499c0`, passaram a [validação Windows](https://github.com/arraialnet/races-suporte/actions/runs/48839671918) e a [geração dos dois portáteis](https://github.com/arraialnet/races-suporte/actions/runs/48839672013). São pacotes de **teste sem assinatura**. Os hashes abaixo são dos ZIPs informados pelo GitHub, não dos executáveis extraídos.

| Arquivo no pacote | Artefato do GitHub Actions | SHA-256 do ZIP |
| --- | --- | --- |
| RacesSuporte.exe | [customer 16556341200](https://github.com/arraialnet/races-suporte/actions/runs/48839672013/artifacts/16556341200) | `c56a8efd8e1831d65fa3efd8ca7a4cd9c15ddfd0103d25d7c286204cc4de8e17` |
| RacesTecnico.exe | [technician 16555211725](https://github.com/arraialnet/races-suporte/actions/runs/48839672013/artifacts/16555211725) | `7e87979e0b38cbc14a16e0da6c323e2996d53586c3e39690c3131dd5b2ddc5a8` |

- Expiração prevista dos artefatos em 11/03/2027. Se indisponíveis, executar manualmente `races-portable.yml` em `races-v2`, conferir o SHA da revisão e registrar os novos hashes. O workflow usa Windows 2022, Rust 1.75, LLVM 15.0.6, vcpkg fixado e recursos `inline,vram,hwcodec`.
- A CI executou `cargo check --features inline,vram,hwcodec --bins --lib` e `cargo test --release --features inline,vram,hwcodec --lib races_`. Na revisão visual foram conferidos os identificadores e eventos, a preservação da lógica anterior, os bytes do logotipo, o YAML e `git diff --check`. Isso não testa o desenho em Sciter nem uma conexão real.
- A [compilação anterior](https://github.com/arraialnet/races-suporte/actions/runs/48645966849) teve ZIPs, executáveis x64, hashes e conteúdo embarcado conferidos. **Os arquivos antigos em outputs da sessão original são dessa compilação rejeitada.** Separar por revisão e validar os novos ZIPs com `Get-FileHash -Algorithm SHA256`, depois cada EXE contra o respectivo `SHA256SUMS.txt`. A execução intermediária 48839282575 antecede o ajuste final.
- A prévia local via navegador foi impedida pela política para URLs de arquivo. A revisão automática não concluiu a aprovação do download do visualizador Sciter por limite de uso. A captura histórica foi consultada, mas ainda não há comparação visual dos novos executáveis abertos.

## Oracle e estado operacional observado

Ubuntu ARM64, Docker 28.0.4 e Compose 2.34. O domínio é `windows.sw2.com.br`. Na VPS, partir de `~/races-suporte-server`. O projeto Compose chama-se `races`. O segundo arquivo é específico do Oracle e deve ser preservado. Para conferir sem reiniciar serviços, o usuário pode executar:

```sh
cd "$HOME/races-suporte-server"
sudo docker compose -p races -f deploy/compose.yml -f deploy/compose.oracle.yml ps
sudo ss -lnt | grep -E ':(18083|22117|22118|22119|24443|24444)\b'
for port in 443 24443 24444 22118; do
  echo "$port"
  echo | openssl s_client -connect "127.0.0.1:$port" -servername windows.sw2.com.br 2>/dev/null | openssl x509 -noout -subject -issuer -dates -fingerprint -sha256
done
```

| Componente | Situação verificada |
| --- | --- |
| Banco e API | MariaDB 10.11 saudável, sem porta pública. Apache no contêiner em 8080, publicado só em 127.0.0.1:18083. O arquivo local `deploy/apache-remoteip.conf` confia no gateway da rede Docker para o IP encaminhado. Se a rede mudar, conferir o gateway e retestar a origem antes de confiar nos limites por IP. |
| HAProxy | Contêiner separado `races-tls`, rede do host, configuração em `/etc/races/haproxy.cfg`. API pública em `https://windows.sw2.com.br:24443/index.php` apenas POST. Relay TLS público em TCP 22118. Validação interna em 127.0.0.1:24444/internal.php, somente POST autenticado. |
| Relay | `races-relay-1` escuta apenas em 127.0.0.1 nas portas 22117 e 22119. Dentro dele o domínio resolve para loopback para validar TLS pelo nome no acesso interno. Preservar o mapeamento local do override. |
| Rede | UFW inativo, INPUT com REJECT final. O usuário liberou TCP 24443 e 22118 no host e na nuvem. Testes externos alcançaram ambos. Persistência após reinício ainda não comprovada. Manter 18083, 24444, 22117 e 22119 internas. |
| Serviços existentes | Traefik em 80/443, RustDesk convencional em 21115–21119, Chatwoot, Portainer e Evolution API. Não interromper esses serviços. |

Resultados registrados no ambiente de teste:

- GET público retornou 403. POST com JSON vazio em `index.php` retornou 400 com `invalid_request`. Acesso público a `internal.php` foi bloqueado com 403 e POST interno sem credencial retornou 401. São testes negativos, não comprovam login válido.
- Relay validou nome e certificado, apresentou desafio de 32 bytes e rejeitou prova inválida e mensagem de console legado. O alcance externo da API e do relay foi conferido após a liberação de portas. A primeira matrícula foi informada pelo usuário. Falta o caminho positivo completo.

## Certificados e trabalho ainda fora do Git

O certificado Certbot com autenticador manual usado nos PEM do HAProxy tinha vencimento em **30/12/2026**. A rota HTTP de webroot retornou 404 porque o Traefik já processa HTTP-01 em `web`. Foi criado o auxiliar nginx `races-acme` na rede `portainer_default`, com rota HTTPS restrita ao domínio e ao prefixo do desafio, usando `websecure` e o resolvedor `leresolver`. A porta 443 inicialmente serviu o certificado padrão. Depois a consulta externa mostrou Let's Encrypt com validade até 11/03/2027 e a sonda `/.well-known/acme-challenge/races-probe` respondeu 200. O sincronizador abaixo propaga a emissão em 443 para o HAProxy.

O sincronizador e as unidades systemd foram publicados no [commit f8497c5 do servidor](https://github.com/arraialnet/races-suporte-server/commit/f8497c5c5574309d9690cf115ef2e7d0893810ff). Procedimento em [deploy/ORACLE-TLS.md](https://github.com/arraialnet/races-suporte-server/blob/f8497c5c5574309d9690cf115ef2e7d0893810ff/deploy/ORACLE-TLS.md), começando por `sudo python3 -I deploy/sync-traefik-cert.py --check`. A verificação prévia passou. O usuário fez backup privado dos dois PEM e instalou o serviço e o timer no Oracle. Não copiar o conteúdo de `acme.json` para o chat. O script lê o armazenamento do Traefik montado em `/acme.json`, seleciona o domínio, valida certificado, chave, cadeia, nome e validade, usa trava e substituição atômica de `/etc/races/tls/api.pem` e `relay.pem`, valida a configuração, recarrega o HAProxy com USR2 e compara o certificado servido em 24443, 24444 e 22118. Tenta restaurar os PEM anteriores em caso de falha. Testes simulados cobriram SAN nulo, domínio incorreto, reversão após falha de configuração ou de TLS e idempotência. Em 11/12/2026 às 17h31 (-03), a primeira execução sincronizou e verificou as três portas do HAProxy. O serviço oneshot terminou com sucesso e o timer ficou habilitado duas vezes ao dia. Primeira execução agendada para 12/12 às 00h24 (-03). A verificação externa confirmou nome, cadeia e a mesma impressão digital SHA-256 nas portas 443, 24443 e 22118, com validade até 11/03/2027 às 00h41 UTC. A porta 24444 foi verificada internamente pelo serviço.

Os avisos de descoberta do Traefik sobre porta ausente em contêineres de rede do host não demonstram falha de emissão. Avaliar `traefik.enable=false` apenas nos serviços próprios que não usam descoberta, na próxima manutenção planejada. Não alterar o RustDesk existente para silenciar logs.

## Próximos passos e critérios de conclusão

1. Os dois ZIPs de `a3499c0` foram baixados em `outputs/a3499c0/` na área de trabalho original. SHA-256 dos ZIPs, CRC e hashes dos EXEs conferidos em 11/12/2026. Em outro computador, baixar pelos links acima e verificar novamente. Abrir as janelas em Windows x64, conferir logo, ícone, dimensões, alinhamento, legibilidade, rodapé, teclado, foco, rolagem e estados de erro em 100%, 125% e 150%. Comparar com a referência aprovada. Verificar especialmente a tela do Técnico após o login e a confirmação no Suporte. Registrar capturas sem dados sensíveis.
2. Após o primeiro horário agendado, conferir `sudo systemctl list-timers races-cert-sync.timer --no-pager` e `sudo journalctl -u races-cert-sync.service -n 12 --no-pager`. Ainda não foi observada uma renovação futura do Traefik nem foi necessário executar reversão real. Confirmar persistência do firewall sem reiniciar a VPS só para testar.
3. Em duas máquinas autorizadas, testar login com MFA, geração, resgate, identificação, recusa e novo código, consentimento, conexão, imagem, teclado, mouse, transferência permitida e encerramento pelas duas pontas. Confirmar que fechar ou revogar impede novo acesso. Verificar expiração, reutilização, tentativas simultâneas, prova inválida e indisponibilidade da API em ambiente de teste.
4. Testar separadamente o ID RustDesk público e o próprio. Conferir que a compatibilidade não permite usar o relay protegido sem autorização. Verificar limpeza de sessões e agendamento de `api/bin/cleanup.php`. Registrar resultados e falhas sem segredos.
5. Só considerar a entrega pronta após validação visual pelo usuário e sessão real demonstrada. Registrar a revisão testada, manter os pacotes sem assinatura identificados como teste e tratar assinatura e distribuição definitiva como etapa posterior.
