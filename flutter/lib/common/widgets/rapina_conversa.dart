import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/widgets/rapina_imagens.dart';
import 'package:flutter_hbb/desktop/widgets/tabbar_widget.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/utils/http_service.dart' as http;
import 'package:get/get.dart';
import 'package:uuid/uuid.dart';
import 'package:window_manager/window_manager.dart';

const _aba = 'Falar com um técnico';
const _opcaoNome = 'rapina-conversa-nome';
const _semResposta =
    'O servidor da Rapina não respondeu. Confira a internet e tente de novo.';

/// Mensagem que pode ser mostrada à pessoa.
class _Falha implements Exception {
  final String mensagem;
  _Falha(this.mensagem);
}

class _Mensagem {
  final int id;
  final String autor;
  final String nome;
  final String texto;
  final bool temImagem;
  final DateTime enviadaEm;
  _Mensagem(Map<String, dynamic> m)
      : id = m['id'],
        autor = m['autor'],
        nome = m['nome'] ?? '',
        texto = m['texto'] ?? '',
        temImagem = m['temImagem'] == true,
        enviadaEm = DateTime.parse(m['enviadaEm']).toLocal();
}

/// Conversa de texto e imagens que a pessoa inicia com os técnicos que estão no painel, sem conexão
/// remota. O computador se identifica como no sinal de vida, com o ID e o UUID.
///
/// Só pergunta ao servidor enquanto existe conversa aberta: os técnicos não começam conversas.
class RapinaConversa extends ChangeNotifier {
  RapinaConversa._();
  static final instancia = RapinaConversa._();

  /// Falso até a primeira resposta do servidor.
  bool pronta = false;
  bool semServidor = false;
  int? id;
  bool encerrada = false;
  String encerradaPor = '';
  int naoLidas = 0;
  List<Map<String, dynamic>> tecnicos = [];
  final List<_Mensagem> mensagens = [];

  /// A aba da conversa está à vista. Quem lê é a pessoa, então a janela também precisa do foco.
  bool abaVisivel = false;

  final Map<int, Future<Uint8List>> _imagens = {};
  final Map<String, Future<void>> _filas = {};
  Timer? _relogio;
  bool _iniciada = false;
  bool _buscando = false;

  bool get aberta => id != null && !encerrada;

  void iniciar() {
    if (_iniciada) return;
    _iniciada = true;
    buscar();
  }

  /// O cliente HTTP do aplicativo guarda a resposta pelo endereço, então duas chamadas iguais não
  /// podem correr juntas.
  Future<Map<String, dynamic>> _chamar(
      String rota, Map<String, dynamic> dados) async {
    final anterior = _filas[rota] ?? Future.value();
    final fim = Completer<void>();
    _filas[rota] = fim.future;
    await anterior;
    try {
      final api = await bind.mainGetApiServer();
      final http.Response r;
      try {
        r = await http.post(Uri.parse('$api/api/conversa/$rota'),
            headers: {'Content-Type': 'application/json'},
            body: jsonEncode({
              'id': await bind.mainGetMyId(),
              'uuid': await bind.mainGetUuid(),
              ...dados,
            }));
      } catch (e) {
        debugPrint('Conversa, $rota: $e');
        throw _Falha(_semResposta);
      }
      if (r.statusCode == 200) {
        return r.body.isEmpty ? {} : jsonDecode(r.body);
      }
      if (r.statusCode < 500) {
        try {
          final erro = jsonDecode(r.body)['error'];
          if (erro is String) throw _Falha(erro);
        } on FormatException catch (_) {}
      }
      throw _Falha(_semResposta);
    } finally {
      fim.complete();
    }
  }

  Future<bool> _naTela() async =>
      abaVisivel &&
      await windowManager.isVisible() &&
      await windowManager.isFocused();

  Future<void> buscar() async {
    if (_buscando) return;
    _buscando = true;
    _relogio?.cancel();
    final lendo = await _naTela();
    try {
      final ultima = mensagens.isEmpty ? 0 : mensagens.last.id;
      final r = await _chamar('estado', {
        if (id != null) 'conversa': id,
        'desde': ultima,
        if (lendo) 'lida': ultima,
      });
      _receber(r, lendo);
      semServidor = false;
      pronta = true;
    } on _Falha {
      semServidor = true;
    } catch (e) {
      debugPrint('Conversa: $e');
      semServidor = true;
    } finally {
      _buscando = false;
    }
    notifyListeners();
    if (semServidor || !pronta) {
      _relogio = Timer(const Duration(seconds: 20), buscar);
    } else if (aberta || naoLidas > 0) {
      _relogio = Timer(Duration(seconds: abaVisivel ? 3 : 10), buscar);
    }
  }

  void _receber(Map<String, dynamic> r, bool lendo) {
    final Map<String, dynamic>? c = r['conversa'];
    if (c == null) {
      _limpar();
      return;
    }
    if (c['id'] != id) {
      _limpar();
      id = c['id'];
    }
    encerrada = c['encerradaEm'] != null;
    encerradaPor = c['encerradaPor'] ?? '';
    tecnicos = List<Map<String, dynamic>>.from(r['tecnicos']);
    final ultima = mensagens.isEmpty ? 0 : mensagens.last.id;
    final novas = [
      for (final m in r['mensagens'])
        if (m['id'] > ultima) _Mensagem(m)
    ];
    mensagens.addAll(novas);
    final antes = naoLidas;
    naoLidas = c['naoLidas'];
    // Chama a atenção na primeira resposta; as seguintes não tomam o foco de novo.
    final deTecnico = novas.any((m) => m.autor == 'TECNICO');
    if (!lendo && antes == 0 && naoLidas > 0 && deTecnico) {
      rapinaAbrirConversa();
      windowOnTop(null);
    }
  }

  void _limpar() {
    id = null;
    encerrada = false;
    naoLidas = 0;
    tecnicos = [];
    mensagens.clear();
    _imagens.clear();
  }

  Future<Map<String, dynamic>> inicio() => _chamar('inicio', {});

  Future<void> abrir(String nome, List<int> escolhidos, String texto,
      RapinaImagem? imagem, String nonce) async {
    await _chamar('abrir', {
      'contato': nome,
      'tecnicos': escolhidos,
      'texto': texto,
      if (imagem != null) 'imagem': imagem.base64,
      'nonce': nonce,
    });
    await buscar();
  }

  Future<void> enviar(String texto, RapinaImagem? imagem, String nonce) =>
      _chamar('enviar', {
        'conversa': id,
        'texto': texto,
        if (imagem != null) 'imagem': imagem.base64,
        'nonce': nonce,
      });

  Future<void> encerrar() async {
    await _chamar('encerrar', {'conversa': id});
    await buscar();
  }

  Future<Uint8List> imagem(int mensagem) =>
      _imagens[mensagem] ??= _chamar('imagem', {
        'conversa': id,
        'mensagem': mensagem
      }).then((r) => base64Decode(r['dados'])).onError((e, s) {
        _imagens.remove(mensagem);
        return Future.error(e ?? _semResposta, s);
      });
}

void rapinaAbrirConversa() {
  Get.find<DesktopTabController>().add(TabInfo(
    key: _aba,
    label: _aba,
    selectedIcon: Icons.chat,
    unselectedIcon: Icons.chat_outlined,
    page: const _Pagina(key: ValueKey(_aba)),
  ));
}

/// Fica na tela inicial, abaixo do ID.
class RapinaConversaBotao extends StatefulWidget {
  const RapinaConversaBotao({Key? key}) : super(key: key);

  @override
  State<RapinaConversaBotao> createState() => _RapinaConversaBotaoState();
}

class _RapinaConversaBotaoState extends State<RapinaConversaBotao> {
  @override
  void initState() {
    super.initState();
    RapinaConversa.instancia.iniciar();
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: RapinaConversa.instancia,
      builder: (context, _) {
        final c = RapinaConversa.instancia;
        final texto = c.naoLidas > 0
            ? (c.naoLidas == 1 ? '1 mensagem nova' : '${c.naoLidas} mensagens novas')
            : c.aberta
                ? 'Ver a conversa'
                : _aba;
        return SizedBox(
          width: double.infinity,
          child: ElevatedButton.icon(
            onPressed: rapinaAbrirConversa,
            icon: Icon(
                c.naoLidas > 0 ? Icons.mark_chat_unread : Icons.chat_outlined,
                size: 18),
            label: FittedBox(fit: BoxFit.scaleDown, child: Text(texto)),
            style: ElevatedButton.styleFrom(
              backgroundColor: MyTheme.accent,
              foregroundColor: Colors.white,
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 14),
            ),
          ),
        ).marginOnly(left: 14, right: 14, top: 14, bottom: 6);
      },
    );
  }
}

class _Pagina extends StatefulWidget {
  const _Pagina({Key? key}) : super(key: key);

  @override
  State<_Pagina> createState() => _PaginaState();
}

class _PaginaState extends State<_Pagina> with AutomaticKeepAliveClientMixin {
  final _conversa = RapinaConversa.instancia;
  final _nome = TextEditingController();
  final _texto = TextEditingController();
  final _rolagem = ScrollController();
  final _focoTexto = FocusNode();
  final List<RapinaImagem> _imagens = [];
  final Set<int> _escolhidos = {};
  Worker? _abas;
  Timer? _atualizaInicio;
  List<Map<String, dynamic>>? _online;
  String? _aviso;
  String? _erro;
  String _nonce = const Uuid().v4();
  bool _ocupado = false;
  bool _novaConversa = false;
  int _ultimaMostrada = 0;

  @override
  bool get wantKeepAlive => true;

  bool get _escolhendo =>
      _conversa.pronta && (_conversa.id == null || (_conversa.encerrada && _novaConversa));

  @override
  void initState() {
    super.initState();
    _nome.text = bind.mainGetLocalOption(key: _opcaoNome);
    final abas = Get.find<DesktopTabController>();
    // A aba continua montada quando a pessoa volta ao início.
    conferir() => _conversa.abaVisivel =
        abas.state.value.tabs.isNotEmpty &&
            abas.state.value.selectedTabInfo.key == _aba;
    conferir();
    _abas = ever(abas.state, (_) {
      final antes = _conversa.abaVisivel;
      conferir();
      if (_conversa.abaVisivel && !antes) _conversa.buscar();
    });
    _conversa.addListener(_mudou);
    _conversa.buscar();
    _buscarInicio();
    _atualizaInicio =
        Timer.periodic(const Duration(seconds: 15), (_) => _buscarInicio());
  }

  @override
  void dispose() {
    _conversa.removeListener(_mudou);
    _conversa.abaVisivel = false;
    _abas?.dispose();
    _atualizaInicio?.cancel();
    _nome.dispose();
    _texto.dispose();
    _rolagem.dispose();
    _focoTexto.dispose();
    super.dispose();
  }

  void _mudou() {
    if (!mounted) return;
    if (_conversa.aberta) _novaConversa = false;
    final ultima =
        _conversa.mensagens.isEmpty ? 0 : _conversa.mensagens.last.id;
    if (ultima != _ultimaMostrada) {
      _ultimaMostrada = ultima;
      WidgetsBinding.instance.addPostFrameCallback((_) => _rolarAoFim());
    }
    setState(() {});
  }

  /// A lista é invertida: o fim da conversa é o começo da rolagem.
  void _rolarAoFim() {
    if (_rolagem.hasClients) _rolagem.jumpTo(0);
  }

  Future<void> _buscarInicio() async {
    if (!_escolhendo && _online != null) return;
    if (!_conversa.abaVisivel && _online != null) return;
    try {
      final r = await _conversa.inicio();
      if (!mounted) return;
      setState(() {
        _online = List<Map<String, dynamic>>.from(r['tecnicos']);
        _aviso = r['aviso'];
        _escolhidos.retainAll(_online!.map((t) => t['id'] as int));
      });
    } catch (e) {
      debugPrint('Técnicos no painel: $e');
    }
  }

  Future<void> _executar(Future<String?> Function() acao) async {
    if (_ocupado) return;
    setState(() {
      _ocupado = true;
      _erro = null;
    });
    String? falha;
    try {
      falha = await acao();
    } on _Falha catch (e) {
      falha = e.mensagem;
    } catch (e) {
      debugPrint('Conversa: $e');
      falha = _semResposta;
    }
    if (!mounted) return;
    setState(() {
      _ocupado = false;
      _erro = falha;
    });
  }

  Future<void> _anexar(List<String> caminhos) =>
      _executar(() => rapinaAnexar(_imagens, caminhos));

  Future<void> _escolherImagens() async {
    final caminhos = await rapinaEscolherImagens();
    if (caminhos.isNotEmpty) await _anexar(caminhos);
  }

  /// O texto acompanha a primeira imagem; as outras seguem em mensagens próprias. O que já chegou sai
  /// da tela, e uma nova tentativa usa o mesmo código para o servidor não repetir.
  Future<void> _enviar() async {
    if (_ocupado) return;
    final texto = _texto.text.trim();
    if (texto.isEmpty && _imagens.isEmpty) return;
    final nome = _nome.text.trim();
    if (_escolhendo && nome.isEmpty) {
      setState(() => _erro = 'Escreva o seu nome.');
      return;
    }
    await _executar(() async {
      final primeira = _imagens.isEmpty ? null : _imagens.first;
      if (_escolhendo) {
        await _conversa.abrir(
            nome, _escolhidos.toList(), texto, primeira, _nonce);
        await bind.mainSetLocalOption(key: _opcaoNome, value: nome);
        _novaConversa = false;
      } else {
        await _conversa.enviar(texto, primeira, _nonce);
      }
      _nonce = const Uuid().v4();
      _texto.clear();
      if (primeira != null) _imagens.remove(primeira);
      while (_imagens.isNotEmpty) {
        final i = _imagens.first;
        i.codigo ??= const Uuid().v4();
        await _conversa.enviar('', i, i.codigo!);
        _imagens.remove(i);
      }
      await _conversa.buscar();
      return null;
    });
    _focoTexto.requestFocus();
  }

  void _confirmarEncerrar() {
    gFFI.dialogManager.show((setState, close, context) {
      return CustomAlertDialog(
        title: const Text('Encerrar a conversa?'),
        content: const Text(
            'Você não poderá mais escrever nesta conversa, mas pode começar outra.'),
        actions: [
          dialogButton('Voltar', onPressed: close, isOutline: true),
          dialogButton('Encerrar', onPressed: () {
            close();
            _executar(() async {
              await _conversa.encerrar();
              return null;
            });
          }),
        ],
        onCancel: close,
      );
    });
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final Widget conteudo;
    if (!_conversa.pronta) {
      conteudo = Center(
        child: _conversa.semServidor
            ? Column(mainAxisSize: MainAxisSize.min, children: [
                const Text(_semResposta),
                TextButton(
                    onPressed: _conversa.buscar,
                    child: const Text('Tentar de novo')),
              ])
            : const CircularProgressIndicator(),
      );
    } else {
      conteudo = _escolhendo ? _inicio(context) : _andamento(context);
    }
    return Container(
      color: Theme.of(context).scaffoldBackgroundColor,
      alignment: Alignment.topCenter,
      padding: const EdgeInsets.all(20),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 720),
        child: RapinaColarImagem(colar: () => _anexar(['']), child: conteudo),
      ),
    );
  }

  Widget _inicio(BuildContext context) {
    final online = _online;
    return SingleChildScrollView(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(_aba,
              style: TextStyle(fontSize: 22, fontWeight: FontWeight.w500)),
          if (_aviso != null) _faixa(_aviso!, Icons.schedule),
          const SizedBox(height: 16),
          const Text('Seu nome', style: TextStyle(fontWeight: FontWeight.w500)),
          const SizedBox(height: 6),
          SizedBox(
            width: 340,
            child: TextField(
              controller: _nome,
              maxLength: 80,
              decoration: _decoracao(null),
            ).workaroundFreezeLinuxMint(),
          ),
          if (online != null && online.isNotEmpty) ...[
            const SizedBox(height: 14),
            const Text('Com quem você quer falar?',
                style: TextStyle(fontWeight: FontWeight.w500)),
            const SizedBox(height: 4),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                for (final t in online)
                  FilterChip(
                    avatar: _escolhidos.contains(t['id'])
                        ? null
                        : const Icon(Icons.circle, size: 10, color: Colors.green),
                    label: Text(t['nome']),
                    selected: _escolhidos.contains(t['id']),
                    selectedColor: MyTheme.accent.withOpacity(0.2),
                    onSelected: _ocupado
                        ? null
                        : (sim) => setState(() => sim
                            ? _escolhidos.add(t['id'])
                            : _escolhidos.remove(t['id'])),
                  ),
              ],
            ),
            const SizedBox(height: 6),
            const Text(
                'Escolha um ou mais. Sem escolher, responde o primeiro técnico disponível.',
                style: TextStyle(color: MyTheme.darkGray)),
          ],
          const SizedBox(height: 14),
          const Text('Mensagem', style: TextStyle(fontWeight: FontWeight.w500)),
          const SizedBox(height: 6),
          _escrever('Iniciar conversa'),
          const SizedBox(height: 10),
          const Text('A conversa fica gravada na Rapina.',
              style: TextStyle(color: MyTheme.darkGray)),
        ],
      ),
    );
  }

  Widget _andamento(BuildContext context) {
    final c = _conversa;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: c.tecnicos.isEmpty
                  ? Text(c.encerrada
                      ? 'Conversa encerrada'
                      : 'Esperando um técnico entrar na conversa')
                  : Wrap(
                      spacing: 14,
                      children: [
                        for (final t in c.tecnicos)
                          Row(mainAxisSize: MainAxisSize.min, children: [
                            Icon(
                                t['online'] == true
                                    ? Icons.circle
                                    : Icons.circle_outlined,
                                size: 10,
                                color: t['online'] == true
                                    ? Colors.green
                                    : Colors.grey),
                            const SizedBox(width: 6),
                            Text(
                                t['online'] == true
                                    ? t['nome']
                                    : '${t['nome']} (ausente)',
                                style: const TextStyle(
                                    fontWeight: FontWeight.w500)),
                          ]),
                      ],
                    ),
            ),
            if (!c.encerrada)
              TextButton(
                  onPressed: _ocupado ? null : _confirmarEncerrar,
                  child: const Text('Encerrar conversa')),
          ],
        ),
        const Divider(),
        Expanded(
          child: SelectionArea(
            child: ListView.builder(
              controller: _rolagem,
              reverse: true,
              itemCount: c.mensagens.length,
              itemBuilder: (context, n) =>
                  _balao(context, c.mensagens[c.mensagens.length - 1 - n]),
            ),
          ),
        ),
        if (c.semServidor) _faixa(_semResposta, Icons.cloud_off),
        const Divider(),
        if (c.encerrada)
          Row(
            children: [
              Expanded(
                  child: Text(c.encerradaPor == 'você'
                      ? 'Você encerrou esta conversa.'
                      : 'Conversa encerrada por ${c.encerradaPor}.')),
              ElevatedButton(
                onPressed: () {
                  setState(() {
                    _novaConversa = true;
                    _online = null;
                    _erro = null;
                  });
                  _buscarInicio();
                },
                child: const Text('Nova conversa'),
              ),
            ],
          )
        else
          _escrever('Enviar'),
      ],
    );
  }

  InputDecoration _decoracao(String? dica) => InputDecoration(
        hintText: dica,
        counterText: '',
        isDense: true,
        border: OutlineInputBorder(borderRadius: BorderRadius.circular(8)),
        contentPadding: const EdgeInsets.all(12),
      );

  Widget _escrever(String botao) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        CallbackShortcuts(
          bindings: {
            const SingleActivator(LogicalKeyboardKey.enter): _enviar,
            const SingleActivator(LogicalKeyboardKey.numpadEnter): _enviar,
          },
          child: TextField(
            controller: _texto,
            focusNode: _focoTexto,
            keyboardType: TextInputType.multiline,
            textInputAction: TextInputAction.newline,
            minLines: 2,
            maxLines: 5,
            maxLength: 4000,
            decoration: _decoracao('Enter envia, Shift+Enter quebra a linha'),
          ).workaroundFreezeLinuxMint(),
        ),
        if (_imagens.isNotEmpty)
          Wrap(
            spacing: 8,
            runSpacing: 8,
            children: [
              for (final i in _imagens)
                rapinaMiniatura(
                    i,
                    _ocupado
                        ? null
                        : () => setState(() => _imagens.remove(i))),
            ],
          ).marginOnly(top: 8),
        if (_erro != null)
          Text(_erro!, style: const TextStyle(color: Colors.red))
              .marginOnly(top: 8),
        if (_ocupado) const LinearProgressIndicator().marginOnly(top: 8),
        const SizedBox(height: 8),
        Row(
          children: [
            Expanded(
              child: Wrap(
                children: [
                  TextButton.icon(
                    onPressed: _ocupado ? null : _escolherImagens,
                    icon: const Icon(Icons.image_outlined, size: 18),
                    label: const Text('Anexar imagens'),
                  ),
                  TextButton.icon(
                    onPressed: _ocupado ? null : () => _anexar(['']),
                    icon: const Icon(Icons.content_paste, size: 18),
                    label: const Text('Colar imagem (Ctrl+V)'),
                  ),
                ],
              ),
            ),
            ElevatedButton.icon(
              onPressed: _ocupado ? null : _enviar,
              icon: const Icon(Icons.send, size: 18),
              label: Text(botao),
            ),
          ],
        ),
      ],
    );
  }

  Widget _faixa(String texto, IconData icone) {
    return Container(
      margin: const EdgeInsets.only(top: 12),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: const Color(0xFFFFF3D6),
        borderRadius: BorderRadius.circular(8),
      ),
      child: Row(
        children: [
          Icon(icone, size: 20, color: const Color(0xFF6B4700)),
          const SizedBox(width: 10),
          Expanded(
              child: Text(texto,
                  style: const TextStyle(color: Color(0xFF6B4700)))),
        ],
      ),
    );
  }

  Widget _balao(BuildContext context, _Mensagem m) {
    String dois(int n) => n.toString().padLeft(2, '0');
    final e = m.enviadaEm;
    final quando =
        '${dois(e.day)}/${dois(e.month)} ${dois(e.hour)}:${dois(e.minute)}';
    if (m.autor == 'SISTEMA') {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 8, horizontal: 30),
        child: Text(m.texto,
            textAlign: TextAlign.center,
            style: const TextStyle(color: MyTheme.darkGray)),
      );
    }
    final minha = m.autor == 'CLIENTE';
    return Align(
      alignment: minha ? Alignment.centerRight : Alignment.centerLeft,
      child: Container(
        constraints: const BoxConstraints(maxWidth: 480),
        margin: const EdgeInsets.symmetric(vertical: 4),
        padding: const EdgeInsets.symmetric(vertical: 8, horizontal: 12),
        decoration: BoxDecoration(
          color: minha
              ? MyTheme.accent.withOpacity(0.12)
              : Colors.grey.withOpacity(0.18),
          borderRadius: BorderRadius.circular(8),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('${minha ? 'Você' : m.nome}, $quando',
                style: const TextStyle(fontSize: 12, color: MyTheme.darkGray)),
            if (m.texto.isNotEmpty) Text(m.texto).marginOnly(top: 2),
            if (m.temImagem) _imagem(m.id),
          ],
        ),
      ),
    );
  }

  Widget _imagem(int mensagem) {
    return FutureBuilder<Uint8List>(
      future: _conversa.imagem(mensagem),
      builder: (context, r) {
        if (r.hasError) {
          return TextButton(
            onPressed: () => setState(() {}),
            child: const Text('Imagem não carregada. Tentar de novo'),
          );
        }
        final dados = r.data;
        if (dados == null) {
          return const SizedBox(
              width: 160,
              height: 90,
              child: Center(child: CircularProgressIndicator()));
        }
        return Tooltip(
          message: 'Ampliar',
          child: InkWell(
            onTap: () => _ampliar(dados),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 220),
              child: Image.memory(dados, cacheWidth: 900),
            ),
          ),
        ).marginOnly(top: 6);
      },
    );
  }

  void _ampliar(Uint8List dados) {
    gFFI.dialogManager.show((setState, close, context) {
      final tela = MediaQuery.of(context).size;
      return CustomAlertDialog(
        title: null,
        contentBoxConstraints: BoxConstraints(maxWidth: tela.width * 0.9),
        content: SizedBox(
          width: tela.width * 0.85,
          height: tela.height * 0.65,
          child: InteractiveViewer(maxScale: 6, child: Image.memory(dados)),
        ),
        actions: [dialogButton('Fechar', onPressed: close)],
        onCancel: close,
      );
    });
  }
}
