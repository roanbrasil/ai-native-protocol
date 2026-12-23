FROM scratch
ARG TARGETARCH
COPY --chmod=0555 ai-native-protocol-${TARGETARCH} /ai-native-protocol
USER 65532:65532
ENTRYPOINT ["/ai-native-protocol"]
CMD ["describe"]
