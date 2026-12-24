import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/widgets/login.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/utils/http_service.dart' as http;
import 'package:get/get.dart';
import 'package:url_launcher/url_launcher.dart';

/// Mostra quem está logado, ao lado do campo que inicia as conexões. O histórico da Rapina
/// só registra o técnico quando ele está logado, então a falta de login precisa ficar à vista.
/// Avisa também quando uma requisição dele fica pronta, para ele agendar com o cliente.
class RapinaTecnico extends StatefulWidget {
  const RapinaTecnico({Key? key}) : super(key: key);

  @override
  State<RapinaTecnico> createState() => _RapinaTecnicoState();
}

class _RapinaTecnicoState extends State<RapinaTecnico> {
  Timer? _conferencia;
  Timer? _avisos;
  Worker? _login;
  final _prontas = 0.obs;

  @override
  void initState() {
    super.initState();
    // O login vence ou pode ser encerrado pelo painel com o aplicativo aberto.
    _conferencia = Timer.periodic(const Duration(minutes: 10), (_) {
      if (gFFI.userModel.isLogin) gFFI.userModel.refreshCurrentUser();
    });
    _avisos = Timer.periodic(const Duration(minutes: 2), (_) => _buscarAvisos());
    _login = ever(gFFI.userModel.userName, (_) => _buscarAvisos());
    _buscarAvisos();
  }

  Future<void> _buscarAvisos() async {
    if (!gFFI.userModel.isLogin) {
      _prontas.value = 0;
      return;
    }
    try {
      final api = await bind.mainGetApiServer();
      final resposta = await http.get(
          Uri.parse('$api/api/v1/requisicoes/avisos'),
          headers: getHttpHeaders());
      if (resposta.statusCode == 200 && mounted) {
        _prontas.value = jsonDecode(resposta.body)['prontas'] as int;
      }
    } catch (e) {
      // Sem servidor, fica o último número; a próxima busca corrige.
      debugPrint('Avisos de requisições: $e');
    }
  }

  Future<void> _abrirPainel() async {
    final api = await bind.mainGetApiServer();
    await launchUrl(Uri.parse('$api/programacao/?situacao=agendar'));
  }

  @override
  void dispose() {
    _conferencia?.cancel();
    _avisos?.cancel();
    _login?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Obx(() {
      final logado = gFFI.userModel.isLogin;
      final nome = gFFI.userModel.displayNameOrUserName;
      final linha = Row(
        children: [
          Icon(
            logado ? Icons.account_circle : Icons.account_circle_outlined,
            size: 18,
            color: logado ? MyTheme.accent : Colors.grey,
          ).marginOnly(right: 6),
          Flexible(
            child: Text(
              logado ? 'Técnico: $nome' : 'Técnico não identificado',
              overflow: TextOverflow.ellipsis,
            ),
          ),
          TextButton(
            onPressed: logado ? logOutConfirmDialog : loginDialog,
            child: Text(logado ? 'Sair' : 'Entrar'),
          ).marginOnly(left: 6),
        ],
      );
      if (!logado || _prontas.value == 0) return linha;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          linha,
          Row(
            children: [
              const Icon(Icons.event_available, size: 18, color: Colors.green)
                  .marginOnly(right: 6),
              Flexible(
                child: Text(
                  _prontas.value == 1
                      ? '1 requisição pronta: agende a atualização'
                      : '${_prontas.value} requisições prontas: agende as atualizações',
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              TextButton(
                onPressed: _abrirPainel,
                child: const Text('Ver no painel'),
              ).marginOnly(left: 6),
            ],
          ),
        ],
      );
    });
  }
}
