#ifndef RUNNER_DESENHO_SIMPLES_H_
#define RUNNER_DESENHO_SIMPLES_H_

// Rapina: em alguns computadores a janela abre e fica transparente, só com o contorno. Acontece
// quando o Flutter desenha pela placa de vídeo (Direct3D 11) e o Windows não mostra o resultado,
// como dentro da área de trabalho remota ou em máquina virtual sem placa.
//
// O Flutter já sabe desenhar só com o processador, mas só faz isso quando o Direct3D 11 não abre.
// Aqui o aplicativo escolhe esse caminho sempre, menos para o técnico: quem está logado precisa da
// placa para ver a tela remota com fluidez. Não basta olhar se a sessão é da área de trabalho
// remota, porque o problema também aparece por AnyDesk, que o Windows não distingue de uso local.
//
// Chame antes de criar a janela, com |tecnico| verdadeiro se há um técnico logado. Grava
// RAPINA_DESENHO_SIMPLES=1 no ambiente deste processo, que o Dart e o Rust leem. Para decidir à
// mão, crie a variável de ambiente RAPINA_DESENHO:
//   simples  sempre sem placa de vídeo
//   placa    sempre com placa de vídeo
void EscolherDesenho(bool tecnico);

#endif  // RUNNER_DESENHO_SIMPLES_H_
